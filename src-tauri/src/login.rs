//! Logs in on SoundCloud's own sign-in page, in a window of its own. The page
//! can't call the app (only the bundled UI can), and the session it leaves in
//! the `oauth_token` cookie is all the API needs, so nothing has to be set up.
//!
//! That session lasts about a day. The sign-in also leaves a long-lived refresh
//! cookie, which the website trades for a new session at an address of its own. So
//! `renew` opens a page of the site where nobody can see it and does the same.
//!
//! The server is only sure to clear that cookie when it turns a login down outright.
//! So a renewal that fails with the cookie still there never deletes the login.

use crate::client::AppError;
use crate::store::Token;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{
    webview::{Cookie, NewWindowResponse, PageLoadEvent},
    AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use url::Url;

const WINDOW: &str = "login";
const RENEW_WINDOW: &str = "renew";
const PAGE_WINDOW: &str = "track-page";
const SITE: &str = "soundcloud.com";
const SIGN_IN_URL: &str = "https://soundcloud.com/signin";
const HOME_URL: &str = "https://soundcloud.com/";
/// Any page of the site can ask for a session, and this one has no scripts of its own. On a real
/// page those could renew the session at the same moment, with the same cookie, which
/// is only good once.
const RENEW_URL: &str = "https://soundcloud.com/robots.txt";
/// What the website's own scripts do when a session runs out. The page can't call the
/// app, so the answer's status goes in its title.
const RENEW: &str = "fetch('/n/api/refresh-token', { method: 'POST', credentials: 'include' })\
.then((r) => r.status, () => 0).then((status) => { document.title = `renewed ${status}`; });";
const SESSION_COOKIE: &str = "oauth_token";
const REFRESH_COOKIE: &str = "oauth_refresh_token";
const POLL: Duration = Duration::from_millis(400);
const RENEW_TIMEOUT: Duration = Duration::from_secs(20);
/// How long SoundCloud gets, once its page has loaded, to hand out a session.
/// Long enough for a slow link.
const RENEW_GRACE: Duration = Duration::from_secs(8);
/// SoundCloud's pages can start playing as they load, which would sound over
/// Sound95 and count as a play. These windows are never there for the audio, so
/// `play` fails the way it does when a browser blocks autoplay.
const NO_PLAYBACK: &str = "HTMLMediaElement.prototype.play = () => Promise.reject(new DOMException('Playback is off in this window.', 'NotAllowedError'));\
document.addEventListener('play', (e) => e.target.pause(), true);";

#[cfg_attr(not(debug_assertions), allow(unused_variables))]
fn page_url(real: &str, override_var: &str) -> Url {
    // Lets the mock server in tools/ stand in for the real pages. Compiled out
    // of release builds.
    #[cfg(debug_assertions)]
    if let Some(url) = std::env::var(override_var)
        .ok()
        .and_then(|u| Url::parse(&u).ok())
    {
        return url;
    }
    Url::parse(real).expect("page URL is valid")
}

fn sign_in_url() -> Url {
    page_url(SIGN_IN_URL, "SOUND95_SIGNIN_URL")
}

fn on_site(domain: &str, host: &str) -> bool {
    let domain = domain.trim_start_matches('.');
    domain == host || domain.ends_with(&format!(".{host}"))
}

/// The sign-in site's cookies. Not `cookies_for_url`, which panics if the
/// window closes during the call. None means they couldn't be read.
fn read_cookies(window: &WebviewWindow) -> Option<Vec<Cookie<'static>>> {
    let url = sign_in_url();
    let host = url.host_str().unwrap_or_default();
    let mut cookies = window.cookies().ok()?;
    cookies.retain(|c| on_site(c.domain().unwrap_or_default(), host));
    Some(cookies)
}

fn site_cookies(window: &WebviewWindow) -> Vec<Cookie<'static>> {
    read_cookies(window).unwrap_or_default()
}

fn session(window: &WebviewWindow) -> Option<String> {
    site_cookies(window)
        .into_iter()
        .find(|c| c.name() == SESSION_COOKIE && !c.value().is_empty())
        .map(|c| c.value().to_string())
}

fn forget_session(window: &WebviewWindow) {
    for cookie in site_cookies(window) {
        if cookie.name() == SESSION_COOKIE {
            let _ = window.delete_cookie(cookie);
        }
    }
}

/// Whether the cookie that renews sessions is there, or None if that can't be told.
fn renewable(handle: &AppHandle) -> Option<bool> {
    let cookies = read_cookies(&handle.get_webview_window("main")?)?;
    Some(
        cookies
            .iter()
            .any(|c| c.name() == REFRESH_COOKIE && !c.value().is_empty()),
    )
}

/// Whether SoundCloud still remembers an earlier sign-in here.
pub fn remembered(handle: &AppHandle) -> bool {
    renewable(handle) == Some(true)
}

/// Opens the sign-in window and waits for the session, or for the window to
/// be closed.
pub async fn sign_in(handle: &AppHandle) -> Result<Token, AppError> {
    cancel(handle);
    // An old session would otherwise log straight back in. The cookie that renews
    // it stays: SoundCloud clears that one itself once it's no good, and if this
    // sign-in is closed unfinished the login can still be renewed later. The site's
    // other cookies stay too, or it would ask about those and robots every time.
    if let Some(main) = handle.get_webview_window("main") {
        forget_session(&main);
    }
    let page = WebviewUrl::External(sign_in_url());
    let mut builder = WebviewWindowBuilder::new(handle, WINDOW, page)
        .title("Log In to SoundCloud")
        .inner_size(1000.0, 760.0)
        // Google and Apple sign-in open in pop-ups.
        .on_new_window(|_, _| NewWindowResponse::Allow);
    if let Some(main) = handle.get_webview_window("main") {
        builder = builder.parent(&main).map_err(window_err)?;
    }
    let window = builder.build().map_err(window_err)?;
    loop {
        tokio::time::sleep(POLL).await;
        if handle.get_webview_window(WINDOW).is_none() {
            return Err(AppError::new("login_cancelled", "Login cancelled."));
        }
        if let Some(access) = session(&window) {
            let _ = window.destroy();
            return Ok(Token { access });
        }
    }
}

/// When the renew page last finished loading, after one more load event.
fn last_load(before: Option<Instant>, url: &Url, event: PageLoadEvent) -> Option<Instant> {
    match event {
        // about:blank isn't the site.
        _ if url.scheme() == "about" => before,
        // A redirect starts the wait over.
        PageLoadEvent::Started => None,
        PageLoadEvent::Finished => Some(Instant::now()),
    }
}

/// The page has loaded and still set no session, so it never will.
fn refused(loaded: Option<Instant>) -> bool {
    loaded.is_some_and(|at| at.elapsed() >= RENEW_GRACE)
}

/// How a renewal ended. Only `Refused` is a clear no: SoundCloud answers a login
/// it no longer knows the same way as one it can't look up just now.
#[derive(Debug, PartialEq)]
pub enum Renewal {
    Renewed(String),
    /// SoundCloud cleared its cookie, so it takes a real sign-in.
    Refused,
    /// SoundCloud answered, but without a session or a reason.
    Failed,
    /// No answer, which says nothing about the login.
    Unreachable,
}

/// What came of asking for a session once.
struct Attempt {
    access: Option<String>,
    answered: bool,
}

/// What an attempt says about the login. `renewable` is None if the cookies
/// couldn't be read, say because the app is quitting.
fn outcome(attempt: Attempt, renewable: Option<bool>) -> Renewal {
    match (attempt.access, renewable) {
        (Some(access), _) => Renewal::Renewed(access),
        (None, Some(false)) => Renewal::Refused,
        (None, Some(true)) if attempt.answered => Renewal::Failed,
        (None, _) => Renewal::Unreachable,
    }
}

/// Gets a new session without showing anything.
pub async fn renew(handle: &AppHandle, rejected: &str) -> Renewal {
    // Without the cookie there is nothing to renew with.
    if renewable(handle) == Some(false) {
        return Renewal::Refused;
    }
    let mut result = Renewal::Unreachable;
    // Asking for it is what the website does now. Its pages used to hand one out as
    // they loaded, and may again.
    for ask in [true, false] {
        let Some(attempt) = attempt(handle, rejected, ask).await else {
            return Renewal::Unreachable; // quitting, or a Log Off
        };
        result = outcome(attempt, renewable(handle));
        if result != Renewal::Failed {
            break;
        }
    }
    result
}

/// Opens a page nobody sees and waits for a session. It either asks for one, or is
/// one that might come with it. None means its window was closed.
async fn attempt(handle: &AppHandle, rejected: &str, ask: bool) -> Option<Attempt> {
    let main = handle.get_webview_window("main")?;
    let (url, script) = if ask {
        (page_url(RENEW_URL, "SOUND95_RENEW_URL"), RENEW)
    } else {
        // Pages only hand a session to a visitor without one.
        forget_session(&main);
        (page_url(HOME_URL, "SOUND95_HOME_URL"), NO_PLAYBACK)
    };
    // A page that loads and sets no session never will. Waiting out the whole
    // timeout for it held up every request, and the login prompt with them.
    let loaded = Arc::new(Mutex::new(None));
    let mark = loaded.clone();
    let status = Arc::new(Mutex::new(None));
    let answer = status.clone();
    let window = WebviewWindowBuilder::new(handle, RENEW_WINDOW, WebviewUrl::External(url))
        .initialization_script(script)
        .on_document_title_changed(move |_, title| {
            if let (Some(code), Ok(mut status)) = (answer_of(&title), answer.lock()) {
                *status = Some(code);
            }
        })
        .visible(false)
        .on_page_load(move |_, payload| {
            if let Ok(mut at) = mark.lock() {
                *at = last_load(*at, payload.url(), payload.event());
            }
        })
        .build()
        .ok()?;
    let started = Instant::now();
    let mut access = None;
    let mut answered = false;
    while access.is_none() && !answered && started.elapsed() < RENEW_TIMEOUT {
        // Read before the wait, which gives the answer's cookies time to land.
        let code = status.lock().ok().and_then(|code| *code);
        answered = code.is_some() || refused(loaded.lock().ok().and_then(|at| *at));
        tokio::time::sleep(POLL).await;
        handle.get_webview_window(RENEW_WINDOW)?;
        access = session(&window).filter(|s| s != rejected);
        if code == Some(0) {
            answered = false;
            break;
        }
    }
    let _ = window.destroy();
    Some(Attempt { access, answered })
}

/// The status that `RENEW` left in its page's title. 0 is no answer at all.
fn answer_of(title: &str) -> Option<u16> {
    title.strip_prefix("renewed ")?.parse().ok()
}

/// Shows a track's real SoundCloud page, signed in, for its Like button. SoundCloud's
/// bot check turns away likes sent by an app, but a person on its own page is fine.
/// The page can't call the app, like the sign-in page.
pub fn open_track_page(handle: &AppHandle, link: &str) -> Result<(), AppError> {
    let bad = || AppError::new("bad_request", "Not a SoundCloud page.");
    let url = Url::parse(link).map_err(|_| bad())?;
    if url.scheme() != "https" || !on_site(url.host_str().unwrap_or_default(), SITE) {
        return Err(bad());
    }
    let url = page_url(url.as_str(), "SOUND95_TRACK_PAGE");
    if let Some(window) = handle.get_webview_window(PAGE_WINDOW) {
        window.navigate(url).map_err(window_err)?;
        return window.set_focus().map_err(window_err);
    }
    let mut builder = WebviewWindowBuilder::new(handle, PAGE_WINDOW, WebviewUrl::External(url))
        .initialization_script(NO_PLAYBACK)
        .title("SoundCloud")
        .inner_size(980.0, 720.0);
    if let Some(main) = handle.get_webview_window("main") {
        builder = builder.parent(&main).map_err(window_err)?;
    }
    builder.build().map_err(window_err)?;
    Ok(())
}

pub fn track_page_open(handle: &AppHandle) -> bool {
    handle.get_webview_window(PAGE_WINDOW).is_some()
}

pub fn close_track_page(handle: &AppHandle) {
    if let Some(window) = handle.get_webview_window(PAGE_WINDOW) {
        let _ = window.destroy();
    }
}

fn window_err(e: tauri::Error) -> AppError {
    AppError::new(
        "login_window",
        format!("Could not open the SoundCloud window: {e}"),
    )
}

pub fn cancel(handle: &AppHandle) {
    if let Some(window) = handle.get_webview_window(WINDOW) {
        let _ = window.destroy();
    }
}

/// Closes the windows that would otherwise outlive the main one.
pub fn close_all(handle: &AppHandle) {
    cancel(handle);
    close_track_page(handle);
    if let Some(window) = handle.get_webview_window(RENEW_WINDOW) {
        let _ = window.destroy();
    }
}

/// Removes every cookie a sign-in left behind, Google's and Apple's included.
pub fn forget(handle: &AppHandle) {
    let Some(main) = handle.get_webview_window("main") else {
        return;
    };
    for cookie in main.cookies().unwrap_or_default() {
        let _ = main.delete_cookie(cookie);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_sign_in_site_counts() {
        assert!(on_site("soundcloud.com", "soundcloud.com"));
        assert!(on_site(".soundcloud.com", "soundcloud.com"));
        assert!(on_site("secure.soundcloud.com", "soundcloud.com"));
        assert!(!on_site("evilsoundcloud.com", "soundcloud.com"));
        assert!(!on_site("soundcloud.com.evil.example", "soundcloud.com"));
        assert!(!on_site("", "soundcloud.com"));
    }

    #[test]
    fn only_soundcloud_pages_open() {
        let refused = |link: &str| {
            let url = Url::parse(link).unwrap();
            url.scheme() != "https" || !on_site(url.host_str().unwrap_or_default(), SITE)
        };
        assert!(!refused("https://soundcloud.com/xight/hello"));
        assert!(refused("http://soundcloud.com/xight/hello"));
        assert!(refused("https://soundcloud.com.evil.example/xight"));
        assert!(refused("javascript:alert(1)"));
    }

    #[test]
    fn only_a_cleared_cookie_ends_the_login() {
        let none = |answered| Attempt {
            access: None,
            answered,
        };
        let new = Attempt {
            access: Some("new".into()),
            answered: true,
        };
        assert_eq!(outcome(new, Some(true)), Renewal::Renewed("new".into()));
        assert_eq!(outcome(none(true), Some(false)), Renewal::Refused);
        assert_eq!(outcome(none(true), Some(true)), Renewal::Failed);
        assert_eq!(outcome(none(false), Some(true)), Renewal::Unreachable);
        assert_eq!(outcome(none(true), None), Renewal::Unreachable);
    }

    #[test]
    fn the_answer_comes_from_the_title() {
        assert_eq!(answer_of("renewed 200"), Some(200));
        assert_eq!(answer_of("renewed 0"), Some(0));
        assert_eq!(answer_of("SoundCloud"), None);
    }

    #[test]
    fn a_loaded_page_without_a_session_is_a_refusal() {
        use PageLoadEvent::{Finished, Started};
        let site = Url::parse("https://soundcloud.com/").unwrap();
        let blank = Url::parse("about:blank").unwrap();
        let long_ago = Instant::now().checked_sub(RENEW_GRACE).unwrap();
        assert!(!refused(None));
        assert!(!refused(last_load(None, &site, Finished)));
        assert!(refused(Some(long_ago)));
        // A redirect starts the wait over, and about:blank doesn't count.
        assert_eq!(last_load(Some(long_ago), &site, Started), None);
        assert_eq!(last_load(Some(long_ago), &blank, Started), Some(long_ago));
        assert_eq!(last_load(None, &blank, Finished), None);
    }
}
