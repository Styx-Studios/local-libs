//! The token file: where it lives, its name, and what it refuses.

use std::ffi::OsString;
use std::net::TcpListener;
use std::path::PathBuf;

use super::super::{ChannelName, ServerToken, Token, TokenDir};
use super::{TempDir, test_token};

fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
    move |name: &str| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| OsString::from(v))
}

#[test]
fn the_user_folder_is_named_after_the_app() {
    let name = ChannelName::new("localsheets").unwrap();
    let win = TokenDir::for_user_in(&name, true, env(&[("USERPROFILE", "C:/Users/u"), ("XDG_RUNTIME_DIR", "/run/user/1")]));
    assert_eq!(win, Some(TokenDir::at(PathBuf::from("C:/Users/u").join(".localsheets"))));
    let run = TokenDir::for_user_in(&name, false, env(&[("XDG_RUNTIME_DIR", "/run/user/1"), ("HOME", "/home/u")]));
    assert_eq!(run, Some(TokenDir::at(PathBuf::from("/run/user/1").join("localsheets"))));
    let home = TokenDir::for_user_in(&name, false, env(&[("XDG_RUNTIME_DIR", ""), ("HOME", "/home/u")]));
    assert_eq!(home, Some(TokenDir::at(PathBuf::from("/home/u").join(".cache").join("localsheets"))));
    assert_eq!(TokenDir::for_user_in(&name, true, env(&[])), None);
}

#[test]
fn a_generated_token_is_filed_under_the_real_port_when_port_0_was_asked() {
    let tmp = TempDir::new("port0");
    let dir = TokenDir::at(tmp.path().join("localtest"));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    let server = ServerToken::establish_with(&listener, None, Some(&dir)).unwrap();

    assert_eq!(server.file(), Some(dir.file_for_port(port).as_path()));
    assert!(!dir.file_for_port(0).exists(), "no control-0.token");
    assert_eq!(&dir.read_port(port).unwrap(), server.token());
}

#[test]
fn a_chosen_token_writes_no_file() {
    let tmp = TempDir::new("chosen");
    let dir = TokenDir::at(tmp.path().join("localtest"));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let chosen = test_token();
    let server = ServerToken::establish_with(&listener, Some(chosen.clone()), Some(&dir)).unwrap();
    assert_eq!(server.token(), &chosen);
    assert_eq!(server.file(), None);
    assert!(!dir.path().exists());
}

#[test]
fn a_generated_token_with_nowhere_to_go_is_an_error() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    assert!(ServerToken::establish_with(&listener, None, None).is_err());
}

#[test]
fn a_leftover_file_is_replaced() {
    let tmp = TempDir::new("leftover");
    let dir = TokenDir::at(tmp.path().join("localtest"));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::fs::create_dir_all(dir.path()).unwrap();
    std::fs::write(dir.file_for_port(port), "old-token-0123456789\n").unwrap();

    let token = test_token();
    dir.write_for(&listener, &token).unwrap();

    assert_eq!(dir.read_port(port).unwrap(), token);
}

#[test]
fn an_empty_or_short_file_is_no_token() {
    let tmp = TempDir::new("short");
    let dir = TokenDir::at(tmp.path());
    std::fs::write(dir.file_for_port(5), "short\n").unwrap();
    assert!(dir.read_port(5).is_err());
    assert!(dir.read_port(6).is_err(), "no file");
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn mode(p: &std::path::Path) -> u32 {
        std::fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn the_file_is_0600_in_a_0700_folder_even_over_a_loose_leftover() {
        let tmp = TempDir::new("modes");
        let dir = TokenDir::at(tmp.path().join("localtest"));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let path = dir.write_for(&listener, &test_token()).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o666)).unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();

        let path = dir.write_for(&listener, &test_token()).unwrap();

        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(dir.path()), 0o700);
    }

    #[test]
    fn a_leftover_that_is_a_link_is_refused_and_its_target_untouched() {
        let tmp = TempDir::new("link-file");
        let dir = TokenDir::at(tmp.path().join("localtest"));
        std::fs::create_dir_all(dir.path()).unwrap();
        let target = tmp.path().join("victim");
        std::fs::write(&target, "keep me").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::os::unix::fs::symlink(&target, dir.file_for_port(port)).unwrap();

        assert!(dir.write_for(&listener, &test_token()).is_err());
        assert!(dir.read_port(port).is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep me");
        assert!(std::fs::symlink_metadata(dir.file_for_port(port)).unwrap().file_type().is_symlink());
    }

    #[test]
    fn a_folder_that_is_a_link_is_refused() {
        let tmp = TempDir::new("link-dir");
        let elsewhere = tmp.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::set_permissions(&elsewhere, std::fs::Permissions::from_mode(0o755)).unwrap();
        let linked = tmp.path().join("localtest");
        std::os::unix::fs::symlink(&elsewhere, &linked).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();

        assert!(TokenDir::at(&linked).write_for(&listener, &test_token()).is_err());
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
        assert_eq!(mode(&elsewhere), 0o755, "the link's target keeps its mode");
    }
}

#[test]
fn the_token_in_a_file_is_parsed_like_any_other() {
    let tmp = TempDir::new("parse");
    let dir = TokenDir::at(tmp.path());
    std::fs::write(dir.file_for_port(9), "  0123456789abcdef \r\n").unwrap();
    assert_eq!(dir.read_port(9).unwrap(), Token::parse("0123456789abcdef").unwrap());
}
