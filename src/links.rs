//! Decides where an address may open.
//!
//! The player page can only take the window to other Spotify pages. While you are signing in, the
//! window may follow the sign-in wherever it goes (Google, Apple, a school login and so on).
//! Everything else goes to your normal browser, and only when you clicked it.

/// The page the app opens.
pub const HOME: &str = "https://open.spotify.com/";

/// The only host whose page is treated as the player.
const PLAYER: &str = "open.spotify.com";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Go {
    /// Load it in the app's own window.
    Here,
    /// Let the engine open its own small window, which sign-in pages rely on.
    Popup,
    /// Show the mini player instead.
    Mini,
    /// Hand it to the default browser.
    Browser,
    /// Drop it.
    Nowhere,
}

/// The host of an `https` address, with the port if it is an unusual one, or `None` for every other kind of address.
pub fn https_host(url: &str) -> Option<&str> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = rest.split(['/', '\\', '?', '#']).next()?;
    // "https://open.spotify.com@evil.example/" is a page on evil.example.
    let host = authority.rsplit('@').next()?;
    let host = host.strip_suffix(":443").unwrap_or(host);
    let plain = |c: char| c.is_ascii_alphanumeric() || ".-_:[]".contains(c);
    (!host.is_empty() && host.chars().all(plain)).then_some(host)
}

fn is_spotify(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host == "spotify.com" || host.ends_with(".spotify.com")
}

/// True when the address is Spotify's web player, the only page that may talk to the app.
pub fn is_player(url: &str) -> bool {
    https_host(url).is_some_and(|host| host.eq_ignore_ascii_case(PLAYER))
}

fn is_web(url: &str) -> bool {
    https_host(url).is_some() || url.to_ascii_lowercase().starts_with("http://")
}

fn to_browser(url: &str, clicked: bool) -> Go {
    if clicked && is_web(url) { Go::Browser } else { Go::Nowhere }
}

/// The window itself wants to go from page `from` to page `to`.
pub fn navigate(from: &str, to: &str, clicked: bool) -> Go {
    match https_host(to) {
        Some(host) if is_spotify(host) || !is_player(from) => Go::Here,
        _ => to_browser(to, clicked),
    }
}

/// Page `from` wants to open `to` in a new window.
pub fn new_window(from: &str, to: &str, clicked: bool) -> Go {
    let signing_in = !is_player(from);
    match https_host(to) {
        _ if !clicked => Go::Nowhere,
        Some(_) if signing_in => Go::Popup,
        Some(host) if host.eq_ignore_ascii_case("accounts.spotify.com") => Go::Here,
        None if signing_in && to == "about:blank" => Go::Popup,
        // Spotify's own "Open Miniplayer" button asks for an empty window. Ours takes its place.
        None if to == "about:blank" => Go::Mini,
        _ => to_browser(to, clicked),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYER_PAGE: &str = "https://open.spotify.com/playlist/abc?si=1";
    const SIGN_IN: &str = "https://accounts.spotify.com/en/login?continue=x";

    #[test]
    fn finds_the_real_host() {
        assert_eq!(https_host("https://open.spotify.com/"), Some("open.spotify.com"));
        assert_eq!(https_host("HTTPS://open.spotify.com"), Some("open.spotify.com"));
        assert_eq!(https_host("https://open.spotify.com:443/x"), Some("open.spotify.com"));
        assert_eq!(https_host("https://open.spotify.com@evil.example/"), Some("evil.example"));
        assert_eq!(https_host("https://a:b@evil.example#@open.spotify.com"), Some("evil.example"));
        assert_eq!(https_host("https://evil.example\\@open.spotify.com/"), Some("evil.example"));
        assert_eq!(https_host("https://open.spotify.com:8443/"), Some("open.spotify.com:8443"));
        for bad in [
            "http://open.spotify.com/",
            "https:///open.spotify.com",
            "https://open.spotify.com%2eevil.example/",
            "javascript:alert(1)",
            "spotify:track:1",
            "",
        ] {
            assert_eq!(https_host(bad), None, "{bad}");
        }
    }

    #[test]
    fn lookalikes_are_not_the_player() {
        assert!(is_player(PLAYER_PAGE));
        for bad in [
            "https://open.spotify.com.evil.example/",
            "https://openspotify.com/",
            "https://notopen.spotify.com/",
            "https://evil.example/open.spotify.com",
            "http://open.spotify.com/",
            "https://open.spotify.com:8443/",
            SIGN_IN,
        ] {
            assert!(!is_player(bad), "{bad}");
        }
    }

    #[test]
    fn the_player_stays_on_spotify() {
        assert_eq!(navigate(PLAYER_PAGE, HOME, false), Go::Here);
        assert_eq!(navigate(PLAYER_PAGE, SIGN_IN, true), Go::Here);
        assert_eq!(navigate(PLAYER_PAGE, "https://example.org/", true), Go::Browser);
        assert_eq!(navigate(PLAYER_PAGE, "https://spotify.com.evil.example/", true), Go::Browser);
        assert_eq!(navigate(PLAYER_PAGE, "https://evilspotify.com/", true), Go::Browser);
        assert_eq!(navigate(PLAYER_PAGE, "https://open.spotify.com:8443/", true), Go::Browser);
    }

    #[test]
    fn nothing_opens_without_a_click() {
        assert_eq!(navigate(PLAYER_PAGE, "https://example.org/", false), Go::Nowhere);
        for from in [PLAYER_PAGE, SIGN_IN] {
            for to in ["https://example.org/", SIGN_IN, "about:blank"] {
                assert_eq!(new_window(from, to, false), Go::Nowhere, "{from} -> {to}");
            }
        }
    }

    #[test]
    fn only_web_addresses_ever_reach_the_browser() {
        for odd in
            ["file:///C:/Windows/system32/calc.exe", "ms-settings:", "spotify:track:1", "javascript:1", "C:\\x.exe"]
        {
            assert_eq!(navigate(PLAYER_PAGE, odd, true), Go::Nowhere, "{odd}");
            assert_eq!(new_window(PLAYER_PAGE, odd, true), Go::Nowhere, "{odd}");
            assert_eq!(new_window(SIGN_IN, odd, true), Go::Nowhere, "{odd}");
        }
    }

    #[test]
    fn signing_in_may_follow_its_provider() {
        assert_eq!(navigate(SIGN_IN, "https://accounts.google.com/o/oauth2", true), Go::Here);
        assert_eq!(navigate("https://accounts.google.com/x", "https://login.school.example/saml", false), Go::Here);
        assert_eq!(new_window(SIGN_IN, "https://www.facebook.com/dialog", true), Go::Popup);
        assert_eq!(new_window(SIGN_IN, "about:blank", true), Go::Popup);
        assert_eq!(new_window(PLAYER_PAGE, SIGN_IN, true), Go::Here);
    }

    #[test]
    fn the_players_own_mini_player_is_ours() {
        assert_eq!(new_window(PLAYER_PAGE, "about:blank", true), Go::Mini);
    }
}
