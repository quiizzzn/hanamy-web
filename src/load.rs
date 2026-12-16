//! Сколько процессора и памяти занимает каждая часть программы. Нужна странице «Нагрузка».

use crate::apps::js;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{Interface, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::*;

thread_local! {
    /// Прошлый замер: когда и сколько времени процессора ушло у каждого процесса.
    static LAST: RefCell<Option<(Instant, HashMap<u32, u64>)>> = const { RefCell::new(None) };
}

/// Свои процессы: сама программа и всё, что она запустила, кроме чужих программ.
unsafe fn family() -> Vec<(u32, String)> {
    let mut all = Vec::new();
    if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            all.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase()));
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    pick(&all, std::process::id())
}

fn pick(all: &[(u32, u32, String)], me: u32) -> Vec<(u32, String)> {
    let mut out: Vec<(u32, String)> = all.iter().filter(|p| p.0 == me).map(|p| (p.0, p.2.clone())).collect();
    let mut at = 0;
    while at < out.len() {
        let parent = out[at].0;
        for (id, from, name) in all {
            let ours = name == "hanamyweb.exe" || name == "msedgewebview2.exe";
            if *from == parent && ours && !out.iter().any(|o| o.0 == *id) {
                out.push((*id, name.clone()));
            }
        }
        at += 1;
    }
    out
}

/// Время процессора в сотнях наносекунд и память, какую показывает диспетчер задач.
unsafe fn usage(pid: u32) -> Option<(u64, usize)> {
    let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let (mut a, mut b, mut kernel, mut user) = Default::default();
    let time = GetProcessTimes(p, &mut a, &mut b, &mut kernel, &mut user);
    let mut m = PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
    let memory = K32GetProcessMemoryInfo(p, (&mut m as *mut PROCESS_MEMORY_COUNTERS_EX2).cast(), m.cb);
    let _ = CloseHandle(p);
    time.ok()?;
    let t = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    Some((t(kernel) + t(user), if memory.as_bool() { m.PrivateWorkingSetSize } else { 0 }))
}

/// Имя страницы по адресу.
fn page(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |u| u.1);
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    if host != "scene.example" {
        return format!("Вкладка: {}", host.trim_start_matches("www."));
    }
    match path.split(['#', '?']).next().unwrap_or("") {
        "dock.html" => "Панель",
        "panels.html" => "Пуск, календарь, трей",
        "settings.html" => "Оформление (это окно)",
        _ => "Фон рабочего стола",
    }
    .into()
}

unsafe fn names(list: &ICoreWebView2ProcessExtendedInfoCollection) -> windows::core::Result<HashMap<u32, String>> {
    let mut out = HashMap::new();
    let mut count = 0;
    list.Count(&mut count)?;
    for i in 0..count {
        let item = list.GetValueAtIndex(i)?;
        let info = item.ProcessInfo()?;
        let (mut pid, mut kind) = (0, COREWEBVIEW2_PROCESS_KIND_BROWSER);
        info.ProcessId(&mut pid)?;
        info.Kind(&mut kind)?;
        let mut pages: Vec<String> = Vec::new();
        let frames = item.AssociatedFrameInfos()?.GetIterator()?;
        let mut more = windows::core::BOOL(0);
        frames.HasCurrent(&mut more)?;
        while more.as_bool() {
            let mut url = PWSTR::null();
            frames.GetCurrent()?.Source(&mut url)?;
            let name = page(&take_pwstr(url));
            if !pages.contains(&name) {
                pages.push(name);
            }
            frames.MoveNext(&mut more)?;
        }
        let name = match kind {
            COREWEBVIEW2_PROCESS_KIND_BROWSER => "Движок: главный процесс".into(),
            COREWEBVIEW2_PROCESS_KIND_GPU => "Движок: отрисовка".into(),
            COREWEBVIEW2_PROCESS_KIND_RENDERER if pages.len() > 1 => format!("{} и ещё {}", pages[0], pages.len() - 1),
            COREWEBVIEW2_PROCESS_KIND_RENDERER => pages.pop().unwrap_or_else(|| "Запасной процесс для вкладки".into()),
            _ => "Движок: сеть, звук, хранилище".into(),
        };
        out.insert(pid as u32, name);
    }
    Ok(out)
}

unsafe fn report(names: &HashMap<u32, String>) -> String {
    let now = Instant::now();
    let last = LAST.take();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    let mut times = HashMap::new();
    let mut rows = Vec::new();
    for (pid, exe) in family() {
        let Some((time, memory)) = usage(pid) else { continue };
        times.insert(pid, time);
        let cpu = last.as_ref().and_then(|(at, old)| {
            let spent = time.saturating_sub(*old.get(&pid)?) as f64 / 1e7;
            Some(spent / now.duration_since(*at).as_secs_f64().max(0.01) / cores * 100.0)
        });
        let name = match names.get(&pid) {
            Some(n) => n.as_str(),
            None if pid == std::process::id() => "Программа Hanamy Web",
            None if exe == "hanamyweb.exe" => "Сторож панели Windows",
            None => "Движок: вспомогательный",
        };
        rows.push(format!("{{\"id\":{pid},\"n\":{},\"cpu\":{:.2},\"mem\":{:.1}}}", js(name), cpu.unwrap_or(0.0), memory as f64 / 1048576.0));
    }
    LAST.set(Some((now, times)));
    format!("{{\"load\":[{}]}}", rows.join(","))
}

/// Собирает отчёт и отдаёт его в done. Имена страниц движок сообщает с задержкой.
pub unsafe fn measure(env: &ICoreWebView2Environment, done: impl Fn(&str) + 'static) {
    let done = std::rc::Rc::new(done);
    let later = done.clone();
    let asked = env.cast::<ICoreWebView2Environment13>().and_then(|e| {
        e.GetProcessExtendedInfos(&GetProcessExtendedInfosCompletedHandler::create(Box::new(move |_, list| unsafe {
            later(&report(&list.and_then(|l| names(&l).ok()).unwrap_or_default()));
            Ok(())
        })))
    });
    if asked.is_err() {
        done(&report(&HashMap::new()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_own_processes_are_counted() {
        let p = |a, b, n: &str| (a, b, n.to_string());
        let all = [p(1, 0, "explorer.exe"), p(2, 1, "hanamyweb.exe"), p(3, 2, "msedgewebview2.exe"), p(4, 3, "msedgewebview2.exe"), p(5, 2, "steam.exe"), p(6, 1, "msedgewebview2.exe")];
        assert_eq!(pick(&all, 2).iter().map(|p| p.0).collect::<Vec<_>>(), [2, 3, 4]);
        assert_eq!(page("https://scene.example/dock.html"), "Панель");
        assert_eq!(page("https://scene.example/index.html#%7B"), "Фон рабочего стола");
        assert_eq!(page("https://www.youtube.com/watch?v=1"), "Вкладка: youtube.com");
        assert!(unsafe { usage(std::process::id()) }.unwrap().1 > 0);
    }
}
