pub mod jni_bridge;
pub mod jni_sys;
pub mod orientation;
pub mod policy;
pub mod speed;

#[cfg(test)]
mod tests {
    use crate::jni_sys::{decode_mutf8, encode_mutf8};
    use crate::orientation::{
        OrientationController, ORIENTATION_SENSOR_LANDSCAPE, ORIENTATION_UNSPECIFIED,
    };
    use crate::policy::{
        classify_navigation, is_youtube_video_url, should_block_subresource, NAV_ALLOW_WEBVIEW,
        NAV_AUTH_WEBVIEW, NAV_BLOCK, NAV_OPEN_EXTERNAL,
    };
    use crate::speed::{
        clamp_rate, SpeedState, CMD_DECREASE_BY_TWO, CMD_DECREASE_LARGE, CMD_DECREASE_SMALL,
        CMD_INCREASE_BY_TWO, CMD_INCREASE_LARGE, CMD_INCREASE_SMALL, CMD_TOGGLE_AD_BOOST,
    };

    #[test]
    fn speed_math_and_clamping() {
        assert_eq!(clamp_rate(f32::NAN), 1.0);
        assert_eq!(clamp_rate(0.01), 0.25);
        assert_eq!(clamp_rate(99.0), 16.0);
        assert_eq!(clamp_rate(1.37), 1.25);
        assert_eq!(clamp_rate(1.38), 1.5);

        let mut s = SpeedState::default();
        assert_eq!(s.dispatch(CMD_INCREASE_SMALL), 1.25);
        assert_eq!(s.dispatch(CMD_INCREASE_LARGE), 2.0);
        assert_eq!(s.dispatch(CMD_INCREASE_SMALL), 2.25);
        assert_eq!(s.dispatch(CMD_DECREASE_SMALL), 2.0);
        assert_eq!(s.dispatch(CMD_DECREASE_LARGE), 1.0);
        assert_eq!(s.dispatch(CMD_DECREASE_LARGE), 1.0);
        s.set_rate(2.5);
        assert_eq!(s.dispatch(CMD_DECREASE_LARGE), 2.0);
        s.set_rate(0.5);
        assert_eq!(s.dispatch(CMD_DECREASE_LARGE), 1.0);
        assert_eq!(s.dispatch(CMD_INCREASE_BY_TWO), 2.0);
        assert_eq!(s.dispatch(CMD_INCREASE_BY_TWO), 4.0);
        assert_eq!(s.dispatch(CMD_DECREASE_BY_TWO), 2.0);
        assert_eq!(s.dispatch(CMD_DECREASE_BY_TWO), 2.0);
        s.set_rate(3.5);
        assert_eq!(s.dispatch(CMD_INCREASE_BY_TWO), 4.0);
        s.set_rate(3.5);
        assert_eq!(s.dispatch(CMD_DECREASE_BY_TWO), 2.0);
        s.set_rate(0.5);
        assert_eq!(s.dispatch(CMD_DECREASE_BY_TWO), 0.5);

        s.set_rate(2.0);
        s.ad_detected = true;
        assert_eq!(s.effective_rate(), 16.0);
        s.dispatch(CMD_TOGGLE_AD_BOOST);
        assert_eq!(s.effective_rate(), 2.0);
    }

    #[test]
    fn speed_config_roundtrip_and_reset() {
        let mut path = std::env::temp_dir();
        path.push(format!("ytsb_test_cfg_{}.txt", std::process::id()));
        let path_str = path.to_str().unwrap();

        let mut s = SpeedState::default();
        s.set_rate(3.25);
        s.ad_boost_enabled = false;
        s.save_config(path_str);

        let mut loaded = SpeedState::default();
        loaded.load_config(path_str);
        assert_eq!(loaded.user_rate, 3.25);
        assert!(!loaded.ad_boost_enabled);

        // Missing file resets to defaults
        let _ = std::fs::remove_file(&path);
        loaded.load_config(path_str);
        assert_eq!(loaded.user_rate, 1.0);
        assert!(loaded.ad_boost_enabled);
    }

    #[test]
    fn policy_navigation_and_security() {
        assert_eq!(classify_navigation("https://m.youtube.com/watch?v=abc"), NAV_ALLOW_WEBVIEW);
        assert_eq!(classify_navigation("https://m.youtube.com./watch?v=abc"), NAV_ALLOW_WEBVIEW);
        assert_eq!(classify_navigation("https://www.youtube.com/"), NAV_ALLOW_WEBVIEW);
        assert_eq!(classify_navigation("https://youtu.be/abc"), NAV_ALLOW_WEBVIEW);
        assert_eq!(classify_navigation("about:blank"), NAV_ALLOW_WEBVIEW);
        assert_eq!(classify_navigation("about:blankfoo"), NAV_BLOCK);

        // Google auth including ccTLDs (Japan .co.jp, UK .co.uk, etc.) and bare google.<cctld>
        assert_eq!(classify_navigation("https://accounts.google.com/ServiceLogin"), NAV_AUTH_WEBVIEW);
        assert_eq!(classify_navigation("https://accounts.google.co.jp/ServiceLogin"), NAV_AUTH_WEBVIEW);
        assert_eq!(classify_navigation("https://www.google.co.jp/accounts/SetSID"), NAV_AUTH_WEBVIEW);
        assert_eq!(classify_navigation("https://google.co.jp/accounts/SetSID"), NAV_AUTH_WEBVIEW);
        assert_eq!(classify_navigation("https://google.co.uk/ServiceLogin"), NAV_AUTH_WEBVIEW);
        assert_eq!(classify_navigation("https://gds.google.com/web/recoveryoptions"), NAV_AUTH_WEBVIEW);
        assert_eq!(classify_navigation("https://m.youtube.com/signin"), NAV_AUTH_WEBVIEW);
        assert_eq!(classify_navigation("https://consent.youtube.com/m"), NAV_AUTH_WEBVIEW);
        assert_eq!(classify_navigation("https://www.google.com/accounts/SetOSID"), NAV_AUTH_WEBVIEW);
        // Search query containing /login must NOT be misclassified as auth
        assert_eq!(classify_navigation("https://www.google.com/search?q=/login"), NAV_OPEN_EXTERNAL);

        // Multibyte IDN hostnames must never panic on UTF-8 boundaries
        assert_eq!(classify_navigation("https://日本語.example.com/"), NAV_OPEN_EXTERNAL);
        assert_eq!(classify_navigation("https://あいうえお.co.jp/"), NAV_OPEN_EXTERNAL);
        assert_eq!(classify_navigation("https://テストあ/page"), NAV_OPEN_EXTERNAL);

        // Authority confusion attacks MUST be blocked
        assert_eq!(classify_navigation("https://evil.com\\@m.youtube.com/"), NAV_BLOCK);
        assert_eq!(classify_navigation("https://evil.com\\@accounts.google.com/"), NAV_BLOCK);
        assert_eq!(classify_navigation("https://m.youtube.com@evil.com/"), NAV_BLOCK);
        assert_eq!(classify_navigation("https://m.youtube.com/\r\nfoo"), NAV_BLOCK);
        assert_eq!(classify_navigation("http://m.youtube.com/watch?v=abc"), NAV_BLOCK);
        assert_eq!(classify_navigation("http://accounts.google.com/ServiceLogin"), NAV_BLOCK);

        // External & blocked schemes
        assert_eq!(classify_navigation("https://example.com/page"), NAV_OPEN_EXTERNAL);
        assert_eq!(classify_navigation("http://example.com/page"), NAV_OPEN_EXTERNAL);
        assert_eq!(classify_navigation("https://[::1]:8080/test"), NAV_OPEN_EXTERNAL);
        assert_eq!(classify_navigation("mailto:test@example.com"), NAV_OPEN_EXTERNAL);
        assert_eq!(classify_navigation("tel:+819012345678"), NAV_OPEN_EXTERNAL);
        assert_eq!(classify_navigation("javascript:alert(1)"), NAV_BLOCK);
        assert_eq!(classify_navigation("intent://foo"), NAV_BLOCK);
    }

    #[test]
    fn policy_subresource_blocking_and_query_strip() {
        assert!(should_block_subresource("https://googleads.g.doubleclick.net/pagead/viewthroughconversion/123"));
        assert!(should_block_subresource("https://googleads.g.doubleclick.net./pagead/js"));
        assert!(should_block_subresource("https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js"));
        assert!(should_block_subresource("https://www.google-analytics.com/collect"));
        assert!(should_block_subresource("https://m.youtube.com/youtubei/v1/log_event?alt=json"));
        assert!(should_block_subresource("https://m.youtube.com/api/stats/qoe?fmt=243"));
        assert!(should_block_subresource("https://www.youtube.com/ptracking?ei=123"));
        assert!(should_block_subresource("https://tpc.googlesyndication.com/pcs/activeview"));

        // Path patterns must NOT false-positive on unrelated hosts
        assert!(!should_block_subresource("https://example.com/ptracking/info"));
        assert!(!should_block_subresource("https://example.com/pcs/activeview"));
        // Malformed URLs fail closed (symmetric with classify_navigation)
        assert!(should_block_subresource("https://evil.com\\@m.youtube.com/a"));
        assert!(should_block_subresource("https://m.youtube.com/\r\nfoo"));
        // Non-http schemes like data:/blob: are not blocked
        assert!(!should_block_subresource("data:image/png;base64,AAAA"));
        assert!(!should_block_subresource("blob:https://m.youtube.com/123"));

        // Must NOT match query parameters or attestation endpoint
        assert!(!should_block_subresource("https://m.youtube.com/results?search_query=/api/stats/qoe"));
        assert!(!should_block_subresource("https://m.youtube.com/api/stats/atr?ns=yt"));
        assert!(!should_block_subresource("https://rr1---sn-abc.googlevideo.com/videoplayback?id=1"));
        assert!(!should_block_subresource("https://i.ytimg.com/vi/abc/hqdefault.jpg"));
        assert!(!should_block_subresource("https://accounts.google.com/ServiceLogin"));
        assert!(!should_block_subresource("https://www.gstatic.com/youtube/img/logo.png"));
        assert!(!should_block_subresource("https://youtubei.googleapis.com/youtubei/v1/player"));
        assert!(!should_block_subresource("https://m.youtube.com/youtubei/v1/player"));
        assert!(!should_block_subresource("https://m.youtube.com/watch?v=abc"));
    }

    #[test]
    fn video_url_matcher_is_strict() {
        assert!(is_youtube_video_url("https://m.youtube.com/watch?v=abc"));
        assert!(is_youtube_video_url("https://m.youtube.com/shorts/xyz"));
        assert!(is_youtube_video_url("https://m.youtube.com/shorts"));
        assert!(is_youtube_video_url("https://m.youtube.com/live/123"));
        assert!(is_youtube_video_url("https://www.youtube.com/embed/abc"));
        assert!(is_youtube_video_url("https://youtu.be/dQw4w9WgXcQ"));
        assert!(is_youtube_video_url("https://youtu.be/dQw4w9WgXcQ?t=10"));
        assert!(!is_youtube_video_url("https://youtu.be/"));
        assert!(!is_youtube_video_url("https://youtu.be/a/b"));
        assert!(!is_youtube_video_url("https://m.youtube.com/watch_videos?video_ids=1,2"));
        assert!(!is_youtube_video_url("https://evil.com/watch?v=abc"));
        assert!(!is_youtube_video_url("https://m.youtube.com/"));
    }

    #[test]
    fn mutf8_roundtrip() {
        let samples = ["hello", "倍速コントロール", "a\0b", "🚀test"];
        for s in samples {
            let encoded = encode_mutf8(s);
            assert_eq!(*encoded.last().unwrap(), 0);
            let decoded = decode_mutf8(&encoded[..encoded.len() - 1]);
            assert_eq!(decoded, s);
        }
        // Invalid continuation bytes must decode to replacement char instead of corrupting
        assert_eq!(decode_mutf8(&[0xC2, 0x41]), "\u{FFFD}A");
        assert_eq!(decode_mutf8(&[0xE3, 0x81, 0x41]), "\u{FFFD}\u{FFFD}A");
    }

    #[test]
    fn orientation_lifecycle_fixes_stuck_landscape() {
        let mut o = OrientationController::new();
        assert_eq!(o.on_create(), ORIENTATION_UNSPECIFIED);
        assert!(!o.is_fullscreen());

        // Enter fullscreen landscape, then user presses Home (onStop with changingConfigs = false)
        assert_eq!(o.enter_custom_fullscreen(), ORIENTATION_SENSOR_LANDSCAPE);
        assert!(o.is_fullscreen());
        assert!(o.on_stop(false));
        assert!(!o.is_fullscreen());
        assert_eq!(o.on_resume(), ORIENTATION_UNSPECIFIED);

        // Enter faux fullscreen, rotate (onStop with changingConfigs = true) -> preserved
        assert_eq!(o.enter_faux_fullscreen(), ORIENTATION_SENSOR_LANDSCAPE);
        assert!(o.is_faux_fullscreen());
        assert!(!o.on_stop(true));
        assert!(o.is_faux_fullscreen());
        assert_eq!(o.on_resume(), ORIENTATION_SENSOR_LANDSCAPE);

        // SPA navigating to another watch page keeps faux fullscreen
        assert!(!o.on_spa_navigation("https://m.youtube.com/watch?v=xyz"));
        assert!(o.is_faux_fullscreen());

        // SPA navigating to home exits faux fullscreen
        assert!(o.on_spa_navigation("https://m.youtube.com/"));
        assert!(!o.is_fullscreen());
        assert_eq!(o.on_resume(), ORIENTATION_UNSPECIFIED);

        // Abnormal SPA navigation leaving video page also exits CustomView fullscreen
        o.enter_custom_fullscreen();
        assert!(o.on_spa_navigation("https://m.youtube.com/"));
        assert!(!o.is_fullscreen());

        // Full document load between two /watch URLs MUST reset faux fullscreen so Rust & JS stay in sync
        o.enter_faux_fullscreen();
        assert!(o.on_page_started("https://m.youtube.com/watch?v=new"));
        assert!(!o.is_fullscreen());

        // Full document load also exits CustomView
        o.enter_custom_fullscreen();
        assert!(o.on_page_started("https://m.youtube.com/"));
        assert!(!o.is_fullscreen());

        // Relaunch always resets
        o.enter_custom_fullscreen();
        assert_eq!(o.on_new_intent(), ORIENTATION_UNSPECIFIED);
        assert!(!o.is_fullscreen());
    }
}
