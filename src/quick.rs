//! Данные для быстрых настроек и уведомлений: громкость, плеер, радиомодули, лента уведомлений.
//! Всё вызывается из рабочего потока: ответы системы могут занимать десятки миллисекунд.

use crate::apps::js;
use windows::Devices::Radios::*;
use windows::Media::Control::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

unsafe fn speaker() -> windows::core::Result<IAudioEndpointVolume> {
    let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    all.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)
}

/// Громкость 0..100, отрицательная означает «звука нет».
pub unsafe fn volume() -> (i32, bool) {
    speaker()
        .and_then(|s| Ok(((s.GetMasterVolumeLevelScalar()? * 100.0).round() as i32, s.GetMute()?.as_bool())))
        .unwrap_or((-1, false))
}

pub unsafe fn set_volume(v: i32) {
    if let Ok(s) = speaker() {
        let _ = s.SetMasterVolumeLevelScalar(v.clamp(0, 100) as f32 / 100.0, std::ptr::null());
        let _ = s.SetMute(v <= 0, std::ptr::null());
    }
}

pub unsafe fn toggle_mute() {
    if let Ok(s) = speaker() {
        let on = s.GetMute().is_ok_and(|m| m.as_bool());
        let _ = s.SetMute(!on, std::ptr::null());
    }
}

fn player() -> windows::core::Result<GlobalSystemMediaTransportControlsSession> {
    GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.join()?.GetCurrentSession()
}

fn media() -> windows::core::Result<String> {
    let s = player()?;
    let p = s.TryGetMediaPropertiesAsync()?.join()?;
    let playing = s.GetPlaybackInfo()?.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    Ok(format!("{{\"t\":{},\"a\":{},\"on\":{playing}}}", js(&p.Title()?.to_string()), js(&p.Artist()?.to_string())))
}

pub fn media_key(what: &str) {
    let _ = player().and_then(|s| match what {
        "next" => s.TrySkipNextAsync()?.join(),
        "prev" => s.TrySkipPreviousAsync()?.join(),
        _ => s.TryTogglePlayPauseAsync()?.join(),
    });
}

fn radios() -> windows::core::Result<Vec<(&'static str, Radio)>> {
    let all = Radio::GetRadiosAsync()?.join()?;
    let mut out = Vec::new();
    for r in all {
        match r.Kind()? {
            RadioKind::WiFi => out.push(("wifi", r)),
            RadioKind::Bluetooth => out.push(("bluetooth", r)),
            _ => {}
        }
    }
    Ok(out)
}

fn is_on(r: &Radio) -> bool {
    r.State().is_ok_and(|s| s == RadioState::On)
}

pub fn toggle_radio(name: &str) {
    for (_, r) in radios().unwrap_or_default().iter().filter(|(k, _)| *k == name) {
        let _ = r.SetStateAsync(if is_on(r) { RadioState::Off } else { RadioState::On }).and_then(|o| o.join());
    }
}

pub unsafe fn state() -> String {
    let (v, mute) = volume();
    let radios: Vec<String> =
        radios().unwrap_or_default().iter().map(|(k, r)| format!("\"{k}\":{}", is_on(r))).collect();
    format!(
        "{{\"v\":{v},\"mute\":{mute},\"dark\":{},\"radio\":{{{}}},\"media\":{}}}",
        crate::tray::dark(false),
        radios.join(","),
        media().unwrap_or_else(|_| "null".into())
    )
}

// ---------------------------------------------------------------- уведомления

fn listener() -> windows::core::Result<UserNotificationListener> {
    let l = UserNotificationListener::Current()?;
    if l.GetAccessStatus()? != UserNotificationListenerAccessStatus::Allowed {
        l.RequestAccessAsync()?.join()?;
    }
    Ok(l)
}

fn one(n: &UserNotification) -> windows::core::Result<String> {
    let mut lines = Vec::new();
    let visual = n.Notification()?.Visual()?;
    if let Ok(b) = visual.GetBinding(&KnownNotificationBindings::ToastGeneric()?) {
        for t in b.GetTextElements()? {
            lines.push(js(&t.Text()?.to_string()));
        }
    }
    let app = n.AppInfo();
    let name = app.as_ref().ok().and_then(|a| a.DisplayInfo().ok()?.DisplayName().ok()).unwrap_or_default();
    let key = app.as_ref().ok().and_then(|a| a.AppUserModelId().ok()).unwrap_or_default();
    // Время Windows считает сотнями наносекунд с 1601 года.
    let ms = n.CreationTime()?.UniversalTime / 10_000 - 11_644_473_600_000;
    Ok(format!(
        "{{\"id\":{},\"app\":{},\"k\":{},\"at\":{ms},\"t\":[{}]}}",
        n.Id()?,
        js(&name.to_string()),
        js(&key.to_string()),
        lines.join(",")
    ))
}

/// Лента уведомлений, новые первыми. null, если Windows не дала доступ.
pub fn notifications() -> String {
    let all = listener().and_then(|l| l.GetNotificationsAsync(NotificationKinds::Toast)?.join());
    match all {
        Ok(all) => {
            let mut items: Vec<String> = all.into_iter().filter_map(|n| one(&n).ok()).collect();
            items.reverse();
            format!("[{}]", items.join(","))
        }
        Err(_) => "null".into(),
    }
}

/// Убирает одно уведомление или все.
pub fn forget(id: Option<u32>) {
    let _ = listener().and_then(|l| match id {
        Some(id) => l.RemoveNotification(id),
        None => l.ClearNotifications(),
    });
}
