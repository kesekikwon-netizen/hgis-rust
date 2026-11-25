//! The routes the fixture answers, and the HTML of each page.
//!
//! Element ids are the ones the ported scripts look for: `#userId`, `#pwd`, `goLogin()`,
//! `#searchForm`, `#mode` with a `[SPBURE]` letter, `#codedetaCd0`, `#codeCdSg0`,
//! `#searchGisChaRirList`, `#downloadFilesAll`, and `#tabContentDiv`.
//! Route table: `FIXTURES.md` beside this crate.

use std::sync::{Arc, Mutex};

use crate::pages;
use crate::state::{FixtureState, Presentation};

pub(crate) const STATUS_200: &str = "200 OK";
pub(crate) const STATUS_204: &str = "204 No Content";
pub(crate) const STATUS_302: &str = "302 Found";
pub(crate) const STATUS_404: &str = "404 Not Found";
pub(crate) const CT_HTML: &str = "text/html; charset=utf-8";
pub(crate) const CT_ZIP: &str = "application/zip";

/// Answers one request: `(status line, content type, body)`.
pub(crate) fn respond(
    method: &str,
    path: &str,
    body: &str,
    state: &Arc<Mutex<FixtureState>>,
) -> (&'static str, &'static str, Vec<u8>) {
    // The site's login form posts here; a Spring app answers a POST with a redirect back to
    // the landing page, and the browser then shows that page. Answering the page inline would
    // leave the browser on this URL, and the run's probe would read it instead of the login
    // landing page — the stall the first real run against the fixture hit.
    if method == "POST" && path == "/j_spring_security_check" {
        let mut ok = false;
        if let Ok(mut s) = state.lock() {
            let account = s.account.clone();
            ok = matches_login(body, &account);
            s.logged_in = ok;
        }
        // A refused login goes back to the form; a run that is told nothing would submit again
        // and the second answer must be a stop, not a silent loop.
        return if ok {
            (STATUS_302, CT_HTML, Vec::new())
        } else {
            html(pages::login_failed())
        };
    }

    match path {
        // Before login: the form. After login: the frames page, whose child frame holds
        // the download panel — the frame walker in the scripts needs that layout.
        "/user/checkNet.do" => html(&login_or_main(state)),
        "/main.do" => html(pages::main_frames()),
        "/left.do" => html(&with_state(state, |s| {
            pages::left_menu(
                s.require_pledge,
                s.presentation == Presentation::Popup,
                s.page_delay_ms,
            )
        })),
        "/fixture/login-form" => html(&with_state(state, |s| {
            pages::delayed_login(s.page_delay_ms)
        })),
        "/fixture/waiting" => html("<!doctype html><html><body>Loading</body></html>"),
        "/user/data/heritageAgreement.do" => {
            html(&with_state(state, |s| pages::agreement(s.page_delay_ms)))
        }
        "/user/data/heritageDownload.do" => html(&with_state(state, |s| {
            crate::download_page::download_page(
                &s.city,
                s.page_delay_ms,
                s.empty_results,
                s.presentation == Presentation::PopupDownload,
            )
        })),
        "/user/data/heritageDownloadList.do" => html(&pages::search_result(&city(state))),
        "/user/data/heritageDownload/downloadFilesAll.do" => {
            let zip = state
                .lock()
                .ok()
                .and_then(|s| s.zips.values().next().cloned());
            match zip {
                Some(bytes) => (STATUS_200, CT_ZIP, bytes),
                None => (STATUS_404, CT_HTML, b"no zip".to_vec()),
            }
        }
        "/favicon.ico"
        | "/fixture/panel-open"
        | "/fixture/kind-request"
        | "/fixture/search-request"
        | "/fixture/unfiltered-download"
        | "/fixture/confirm-accepted" => (STATUS_204, CT_HTML, Vec::new()),
        _ => (STATUS_404, CT_HTML, b"not found".to_vec()),
    }
}

fn html(body: &str) -> (&'static str, &'static str, Vec<u8>) {
    (STATUS_200, CT_HTML, body.as_bytes().to_vec())
}

fn city(state: &Arc<Mutex<FixtureState>>) -> (String, String) {
    state.lock().map(|s| s.city.clone()).unwrap_or_default()
}

fn with_state(
    state: &Arc<Mutex<FixtureState>>,
    page: impl FnOnce(&FixtureState) -> String,
) -> String {
    state.lock().map(|s| page(&s)).unwrap_or_default()
}

fn login_or_main(state: &Arc<Mutex<FixtureState>>) -> String {
    let logged_in = state.lock().map(|s| s.logged_in).unwrap_or(false);
    if logged_in {
        pages::main_frames().to_owned()
    } else {
        with_state(state, |s| {
            if s.presentation == Presentation::NestedLogin {
                "<!doctype html><html><body><iframe src='/fixture/login-form'></iframe></body></html>".to_owned()
            } else {
                pages::delayed_login(s.page_delay_ms)
            }
        })
    }
}

/// `USER_ID=…&USER_PW=…` matching the fixture's account.
fn matches_login(body: &str, account: &(String, String)) -> bool {
    let mut id = None;
    let mut pw = None;
    for pair in body.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "USER_ID" => id = Some(v.to_owned()),
                "USER_PW" => pw = Some(v.to_owned()),
                _ => {}
            }
        }
    }
    matches!((id, pw), (Some(i), Some(p)) if i == account.0 && p == account.1)
}
