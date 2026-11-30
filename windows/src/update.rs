//! 自动更新：向 GitHub 查最新 Release，和编进程序的版本号（仓库根 VERSION）比对；
//! 有新版先问用户，同意了才下载 zip、按官方 .sha256 验包、解压，最后留一个换文件
//! 脚本等本进程退出后替换 exe 并重新拉起（运行中的 exe 覆盖不了自己）。
//! 查询与下载都借 PowerShell（它解析 JSON、算哈希都现成），Rust 侧不引 HTTP 依赖。

use crate::lang::tr;
use crate::tr_fmt;
use std::path::PathBuf;
use std::sync::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_UPDATE_AVAILABLE: u32 = WM_APP + 20;
pub const WM_UPDATE_NONE: u32 = WM_APP + 21;
pub const WM_UPDATE_FAILED: u32 = WM_APP + 22;
pub const WM_UPDATE_READY: u32 = WM_APP + 23;

const RELEASES_API: &str =
    "https://api.github.com/repos/skyvense/snug-sunlogin/releases/latest";

#[derive(Clone)]
pub struct Latest {
    /// 不带 v 前缀，如 "2.6.4"
    pub version: String,
    pub zip_url: String,
    pub sha_url: String,
}

static PENDING: Mutex<Option<Latest>> = Mutex::new(None);
static FAILURE: Mutex<Option<String>> = Mutex::new(None);
static SWAP_JOB: Mutex<Option<(PathBuf, PathBuf, PathBuf)>> = Mutex::new(None);

/// 本机版本号：构建时 build.rs 从仓库根 VERSION 读入
pub fn current_version() -> &'static str {
    env!("SNUG_VERSION")
}

fn newer(current: &str, latest: &str) -> bool {
    let parse = |s: &str| {
        s.trim()
            .trim_start_matches('v')
            .split('.')
            .map(|p| p.parse::<u32>().unwrap_or(0))
            .collect::<Vec<_>>()
    };
    parse(latest) > parse(current)
}

fn post(hwnd_raw: usize, msg: u32) {
    unsafe {
        let _ = PostMessageW(
            Some(HWND(hwnd_raw as *mut _)),
            msg,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

/// 定时复查间隔：只在启动时查一次不够——程序常驻好几天不重启时，
/// 新版发了也收不到。6 小时一查，有新版才打扰用户，其余静默。
const RECHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(6 * 60 * 60);

/// 后台查新版。manual（用户点了「检查更新」）时没新版/失败也回消息让界面给个说法；
/// 启动时的自动检查只在有新版时才打扰用户。
pub fn spawn_check(hwnd_raw: usize, manual: bool) {
    std::thread::spawn(move || check_once(hwnd_raw, manual));
}

/// 常驻线程：每隔 6 小时静默复查一次新版，和启动那次一样的语义
/// （没新版/失败都不弹窗，只写日志）。
pub fn spawn_periodic_check(hwnd_raw: usize) {
    // 启动时记一行，排障时凭日志就能确认定时复查的线程在跑。
    crate::log::write(&tr_fmt!("自动更新定时复查已启动（每 6 小时）", "Update recheck started (every 6 hours)"));
    std::thread::spawn(move || loop {
        std::thread::sleep(RECHECK_INTERVAL);
        check_once(hwnd_raw, false);
    });
}

fn check_once(hwnd_raw: usize, manual: bool) {
    match fetch_latest() {
        Ok(latest) if newer(current_version(), &latest.version) => {
            *PENDING.lock().unwrap() = Some(latest);
            post(hwnd_raw, WM_UPDATE_AVAILABLE);
        }
        Ok(_) => {
            if manual {
                post(hwnd_raw, WM_UPDATE_NONE);
            }
        }
        Err(e) => {
            crate::log::write(&tr_fmt!("检查更新失败：{e}", "Update check failed: {e}"));
            if manual {
                *FAILURE.lock().unwrap() = Some(e);
                post(hwnd_raw, WM_UPDATE_FAILED);
            }
        }
    }
}

fn fetch_latest() -> Result<Latest, String> {
    // PowerShell 解析 JSON 后只吐一行「版本|zip 地址|sha 地址」
    let script = format!(
        "$r = Invoke-RestMethod '{RELEASES_API}' -Headers @{{ 'User-Agent' = 'SnugWindows' }} -TimeoutSec 20; \
         $zip = $r.assets | Where-Object {{ $_.name -like 'Snug-Sunlogin-Windows-*.zip' }} | Select-Object -First 1; \
         $sha = $r.assets | Where-Object {{ $_.name -eq ($zip.name + '.sha256') }} | Select-Object -First 1; \
         $r.tag_name + '|' + $zip.browser_download_url + '|' + $sha.browser_download_url"
    );
    let (exit, output) = crate::devices::run(
        "powershell.exe",
        &["-NoProfile", "-Command", &script],
    );
    let line = output
        .lines()
        .map(str::trim)
        .find(|l| l.contains('|'))
        .ok_or_else(|| tr_fmt!("查询发布失败（退出码 {exit}）：{}", "Release query failed (exit code {exit}): {}", output.trim()))?;
    let parts: Vec<&str> = line.split('|').collect();
    if parts.len() != 3 || parts[1].is_empty() || parts[2].is_empty() {
        return Err(tr_fmt!("发布信息不完整：{line}", "Release info incomplete: {line}"));
    }
    Ok(Latest {
        version: parts[0].trim().trim_start_matches('v').to_string(),
        zip_url: parts[1].trim().to_string(),
        sha_url: parts[2].trim().to_string(),
    })
}

pub fn take_pending() -> Option<Latest> {
    PENDING.lock().unwrap().take()
}

pub fn take_failure() -> Option<String> {
    FAILURE.lock().unwrap().take()
}

/// 后台下载新版 zip、按 .sha256 验包、解压，并写好换文件脚本；
/// 成功回 WM_UPDATE_READY，界面随后拉起脚本并退出本进程。
pub fn spawn_prepare(hwnd_raw: usize, latest: Latest) {
    std::thread::spawn(move || match prepare(&latest) {
        Ok(()) => post(hwnd_raw, WM_UPDATE_READY),
        Err(e) => {
            crate::log::write(&tr_fmt!("准备更新失败：{e}", "Preparing the update failed: {e}"));
            *FAILURE.lock().unwrap() = Some(e);
            post(hwnd_raw, WM_UPDATE_FAILED);
        }
    });
}

fn prepare(latest: &Latest) -> Result<(), String> {
    let dir = std::env::temp_dir().join("SnugWindowsUpdate");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| tr_fmt!("建临时目录失败：{e}", "Creating the temp folder failed: {e}"))?;
    let zip = dir.join("update.zip");
    let sha = dir.join("update.zip.sha256");
    let out = dir.join("new");
    let script = format!(
        "Invoke-WebRequest '{zip_url}' -OutFile '{zip}' -TimeoutSec 600; \
         Invoke-WebRequest '{sha_url}' -OutFile '{sha}' -TimeoutSec 60; \
         $want = ((Get-Content '{sha}') -split '\\s+')[0].ToUpper(); \
         $got = (Get-FileHash '{zip}' -Algorithm SHA256).Hash.ToUpper(); \
         if ($want -ne $got) {{ throw \"SHA256 mismatch, expected $want got $got\" }}; \
         Expand-Archive '{zip}' -DestinationPath '{out}' -Force; 'DONE'",
        zip_url = latest.zip_url,
        sha_url = latest.sha_url,
        zip = zip.display(),
        sha = sha.display(),
        out = out.display(),
    );
    let (exit, output) = crate::devices::run(
        "powershell.exe",
        &["-NoProfile", "-Command", &script],
    );
    if exit != 0 || !output.contains("DONE") {
        return Err(tr_fmt!("下载/验包/解压失败（退出码 {exit}）：{}", "Download/verify/extract failed (exit code {exit}): {}",
            output.trim()));
    }
    // 换文件脚本：等本进程退出 → 覆盖 exe 与安装脚本 → 重新拉起。
    // 本进程是管理员权限，拉起的 PowerShell 子进程继承权限，覆盖无需再提权。
    // 发布 zip 里有一层版本目录，exe 不在解压根上，要递归找到它所在目录再整套换。
    // 每一步都写 swap.log（和脚本放同一目录）：上次实测换文件静默失败、
    // 老 exe 还在、新进程也没起来，查不到原因；有日志才能定位是没跑起来、
    // 等进程超时、没找到 exe、还是复制被锁。复制重试 5 次，防退出瞬间文件锁未放。
    let swap = "param([int]$OldPid, [string]$Src, [string]$Dst)\n\
        $log = Join-Path (Split-Path $PSCommandPath) 'swap.log'\n\
        function Log($m) { Add-Content $log (\"$(Get-Date -Format HH:mm:ss) \" + $m) }\n\
        try {\n\
        Log \"swap 开始 pid=$OldPid src=$Src dst=$Dst\"\n\
        Wait-Process -Id $OldPid -Timeout 30 -ErrorAction SilentlyContinue\n\
        Log \"旧进程已等完\"\n\
        Start-Sleep -Milliseconds 600\n\
        $exe = Get-ChildItem $Src -Recurse -Filter 'SnugWindows.exe' -ErrorAction Stop | Select-Object -First 1\n\
        if (-not $exe) { Log \"没找到新 exe，退出\"; return }\n\
        $from = $exe.Directory.FullName\n\
        Log \"新 exe 在 $from\"\n\
        $ok = $false\n\
        for ($i = 1; $i -le 5 -and -not $ok; $i++) {\n\
        try { Copy-Item $exe.FullName (Join-Path $Dst 'SnugWindows.exe') -Force -ErrorAction Stop; $ok = $true } catch { Log \"复制第 $i 次失败：$($_.Exception.Message)\"; Start-Sleep -Seconds 1 }\n\
        }\n\
        if (-not $ok) { Log \"复制 5 次都失败，放弃，不拉起\"; return }\n\
        Log \"exe 已替换\"\n\
        $s = Join-Path $from 'setup-virtual-display.ps1'\n\
        if (Test-Path $s) { Copy-Item $s (Join-Path $Dst 'setup-virtual-display.ps1') -Force }\n\
        foreach ($d in @('vdd', 'nefcon')) {\n\
        $sd = Join-Path $from $d\n\
        if (Test-Path $sd) { Copy-Item $sd (Join-Path $Dst $d) -Recurse -Force }\n\
        }\n\
        Log \"拉起新版\"\n\
        Start-Process (Join-Path $Dst 'SnugWindows.exe')\n\
        Log \"完成\"\n\
        } catch { Log \"异常退出：$($_.Exception.Message)\" }\n";
    let swap_path = dir.join("swap.ps1");
    std::fs::write(&swap_path, swap).map_err(|e| tr_fmt!("写换文件脚本失败：{e}", "Writing the swap script failed: {e}"))?;
    let exe = std::env::current_exe().map_err(|e| tr_fmt!("找不到本程序路径：{e}", "Cannot find this program's path: {e}"))?;
    let dst = exe
        .parent()
        .ok_or(tr("本程序不在任何目录里", "This program is not in any directory"))?
        .to_path_buf();
    *SWAP_JOB.lock().unwrap() = Some((swap_path, out, dst));
    Ok(())
}

/// 不弹控制台窗口（和 devices::run 同一个值）。
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// 让子进程脱离父进程所在的作业对象（如果有的话）。
const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;

/// 拉起换文件脚本（独立进程，不等它结束）；界面紧接着退出本进程，脚本等进程
/// 退出后换文件并重新打开新版。
/// 注意：不要用 DETACHED_PROCESS，也不要继承本进程的 stdio——本程序是无控制台
/// 的 GUI 程序，继承来的 stdio 句柄是无效的，PowerShell 起不来。devices::run
/// 用 CREATE_NO_WINDOW + 管道/空 stdio，一直能跑；这里跟它保持一致。
/// 另外加 CREATE_BREAKAWAY_FROM_JOB：真机两次实测，换成 CREATE_NO_WINDOW +
/// 空 stdio 后脚本还是没跑过（swap.log 没生成），怀疑本进程处在某个作业对象
/// 里、退出时把刚拉起的子进程一起杀了；让子进程脱离作业对象再试。
/// 拉起后把子进程 PID 写进日志，万一还不行能对得上。
pub fn launch_swap() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let (swap, src, dst) = SWAP_JOB
        .lock()
        .unwrap()
        .take()
        .ok_or(tr("没有待执行的更新", "No pending update"))?;
    let child = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
            &swap.to_string_lossy(),
            &std::process::id().to_string(),
            &src.to_string_lossy(),
            &dst.to_string_lossy(),
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB)
        .spawn()
        .map_err(|e| tr_fmt!("拉起换文件脚本失败：{e}", "Starting the swap script failed: {e}"))?;
    // 记下子进程 PID 再放手（丢掉句柄不会杀掉子进程，它独立跑完）。
    let pid = child.id();
    drop(child);
    crate::log::write(&tr_fmt!("换文件脚本已拉起，PowerShell PID={pid}", "Swap script started, PowerShell PID={pid}"));
    Ok(())
}
