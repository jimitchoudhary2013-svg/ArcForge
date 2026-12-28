//! Runs the launcher against real processes. On Windows this exercises the job
//! object, the folder scan and force quit exactly as the app uses them.

#[allow(dead_code)]
#[path = "../src/launcher/mod.rs"]
mod launcher;

use launcher::{ask, launch, Ask, AskRequest, GameStatus, LaunchError, LaunchedGame, SpawnRequest};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A stand-in program that runs for roughly `seconds`.
fn sleeper() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(r"C:\Windows\System32\ping.exe")
    } else {
        PathBuf::from("/bin/sleep")
    }
}

fn sleep_args(seconds: u32) -> Vec<String> {
    if cfg!(windows) {
        vec!["-n".into(), (seconds + 1).to_string(), "127.0.0.1".into()]
    } else {
        vec![seconds.to_string()]
    }
}

struct Bystander(Child);

impl Bystander {
    fn start(exe: &Path) -> Self {
        Self(
            Command::new(exe)
                .args(sleep_args(120))
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        )
    }

    fn is_running(&mut self) -> bool {
        self.0.try_wait().unwrap().is_none()
    }
}

impl Drop for Bystander {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// An install folder of our own, with stand-in executables copied in.
fn game_folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gamedeck-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    for file in ["launcher.exe", "overlay.exe", "bin/realgame.exe"] {
        std::fs::copy(sleeper(), dir.join(file)).unwrap();
    }
    dir
}

fn request(exe: PathBuf, args: Vec<String>, install_dir: &Path) -> SpawnRequest {
    SpawnRequest {
        working_dir: exe.parent().unwrap().to_path_buf(),
        exe,
        args,
        elevated: false,
        install_dir: Some(install_dir.to_path_buf()),
    }
}

fn wait_for(game: &mut LaunchedGame, seconds: u64, wanted: impl Fn(GameStatus) -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < deadline {
        if wanted(game.poll()) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    false
}

fn wait_until_dead(game: &mut LaunchedGame) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if !game.is_alive() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// A storefront starts the real game for us, so it is not our child.
#[test]
fn follows_a_game_started_by_someone_else_and_stops_only_that() {
    let dir = game_folder("storefront");
    let mut already_open = Bystander::start(&dir.join("overlay.exe"));
    std::thread::sleep(Duration::from_millis(500));

    let launcher = request(dir.join("launcher.exe"), sleep_args(0), &dir);
    let mut game = launch(&launcher).unwrap();
    let mut real_game = Bystander::start(&dir.join("bin").join("realgame.exe"));

    assert!(
        wait_for(&mut game, 15, |s| s
            == GameStatus::Running { handed_off: true }),
        "the real game should keep the session open"
    );

    game.kill().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert!(
        !real_game.is_running(),
        "force quit should stop the real game"
    );
    assert!(wait_until_dead(&mut game));
    assert!(
        already_open.is_running(),
        "a program that was open before the launch must be left alone"
    );
}

/// Something in a folder full of unrelated programs, like System32.
#[test]
fn force_quit_leaves_neighbours_in_a_shared_folder_alone() {
    let folder = sleeper().parent().unwrap().to_path_buf();
    let shell = folder.join(if cfg!(windows) { "cmd.exe" } else { "sh" });
    let args: Vec<String> = if cfg!(windows) {
        vec!["/C".into(), "ping -n 120 127.0.0.1 >NUL".into()]
    } else {
        vec!["-c".into(), "exec sleep 120".into()]
    };

    if cfg!(not(windows)) {
        // Only Windows folder names are known to be shared.
        return;
    }
    let mut game = launch(&request(shell, args, &folder)).unwrap();
    let mut neighbour = Bystander::start(&sleeper());
    std::thread::sleep(Duration::from_secs(1));
    assert!(game.is_alive());

    game.kill().unwrap();
    assert!(wait_until_dead(&mut game), "the game itself should stop");
    assert!(neighbour.is_running(), "its neighbour must keep running");
}

/// The bootstrapper exits; the program it started stays in the job.
#[cfg(windows)]
#[test]
fn a_job_follows_children_after_their_launcher_exits() {
    let folder = PathBuf::from(r"C:\Windows\System32");
    let args = vec![
        "/C".to_string(),
        "start /B ping -n 120 127.0.0.1 >NUL".to_string(),
    ];
    let mut game = launch(&request(folder.join("cmd.exe"), args, &folder)).unwrap();
    assert!(wait_for(&mut game, 15, |s| s
        == GameStatus::Running { handed_off: true }));
    game.kill().unwrap();
    assert!(wait_until_dead(&mut game));
}

/// Steam, Epic and the rest: we ask, they start the game, we follow the game
/// and leave the launcher alone.
#[test]
fn a_game_started_through_its_launcher_is_followed_without_the_launcher() {
    if cfg!(not(windows)) {
        // Stands in for Windows' shell.
        std::env::set_var("GAMEDECK_OPEN", "/usr/bin/env");
    }
    let game_dir = game_folder("asked");
    let store_dir = game_folder("store");
    let store = store_dir.join("overlay.exe");
    let request = AskRequest {
        ask: Ask::Program {
            exe: store.clone(),
            args: sleep_args(25),
            open_first: false,
        },
        exe: None,
        install_dir: Some(game_dir.clone()),
    };

    let mut game = ask(&request).unwrap();
    assert_eq!(game.poll(), GameStatus::Starting);
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(
        game.poll(),
        GameStatus::Starting,
        "the launcher is not the game"
    );
    assert!(!game.was_seen());
    assert_eq!(launcher::count_running(&store), 1);

    let mut real_game = Bystander::start(&game_dir.join("bin").join("realgame.exe"));
    assert!(wait_for(&mut game, 15, |s| matches!(
        s,
        GameStatus::Running { .. }
    )));
    assert!(game.was_seen());
    assert!(
        game.played() < Duration::from_secs(2),
        "time in the launcher is not playtime: {:?}",
        game.played()
    );

    game.kill().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert!(!real_game.is_running(), "force quit should stop the game");
    assert_eq!(launcher::count_running(&store), 1, "and only the game");
}

/// Pressing Play while the game is already open picks that game up.
#[test]
fn a_game_that_is_already_open_counts_as_started() {
    if cfg!(not(windows)) {
        std::env::set_var("GAMEDECK_OPEN", "/usr/bin/env");
    }
    let dir = game_folder("already");
    let exe = dir.join("bin").join("realgame.exe");
    let mut open = Bystander::start(&exe);
    let mut other = Bystander::start(&dir.join("overlay.exe"));
    std::thread::sleep(Duration::from_millis(500));

    let mut game = ask(&AskRequest {
        ask: Ask::Program {
            exe: dir.join("launcher.exe"),
            args: sleep_args(0),
            open_first: false,
        },
        exe: Some(exe),
        install_dir: Some(dir),
    })
    .unwrap();
    assert!(wait_for(&mut game, 10, |s| matches!(
        s,
        GameStatus::Running { .. }
    )));
    game.kill().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert!(!open.is_running());
    assert!(wait_until_dead(&mut game));
    assert!(
        other.is_running(),
        "something that was open before is left alone"
    );
}

#[test]
fn a_launcher_that_is_gone_says_so() {
    let result = ask(&AskRequest {
        ask: Ask::Program {
            exe: std::env::temp_dir().join("no-such-launcher.exe"),
            args: vec![],
            open_first: true,
        },
        exe: None,
        install_dir: None,
    });
    assert!(matches!(result, Err(LaunchError::Missing(_))));
}

/// What happens when Steam was uninstalled but its games are still listed.
#[cfg(windows)]
#[test]
fn a_link_nothing_handles_is_an_error() {
    let result = ask(&AskRequest {
        ask: Ask::Link("gamedeck-test-no-such-launcher://play/1".into()),
        exe: None,
        install_dir: None,
    });
    assert!(matches!(result, Err(LaunchError::NoLauncher(_))));
}

#[test]
fn a_program_that_closes_at_once_ends_with_almost_no_playtime() {
    let dir = game_folder("instant");
    let mut game = launch(&request(dir.join("launcher.exe"), sleep_args(0), &dir)).unwrap();
    assert!(wait_for(&mut game, 45, |s| matches!(
        s,
        GameStatus::Exited { exit_code: Some(0) }
    )));
    assert!(
        game.played() < Duration::from_secs(5),
        "{:?}",
        game.played()
    );
}

#[test]
fn a_missing_file_says_so() {
    let dir = std::env::temp_dir();
    let missing = dir.join("no-such-game.exe");
    assert!(matches!(
        launch(&request(missing, vec![], &dir)),
        Err(LaunchError::Missing(_))
    ));
}
