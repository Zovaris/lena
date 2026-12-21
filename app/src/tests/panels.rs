//! What the native panels share: a caption on top, the key row at the foot, and one template for
//! their missing-tool, empty and loading states.

use super::*;

fn scene_named(name: &str) -> fn(&mut State) {
    crate::scenes::SCENES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, f)| *f)
        .unwrap()
}

#[test]
fn every_native_panel_has_a_caption_and_a_key_row() {
    for (scene, footer) in [
        ("docker", "docker-footer"),
        ("system-a", "system-keys"),
        ("git-a", "git-keys"),
    ] {
        let rt = frame(scene_named(scene));
        let id = rt.state.tabs[rt.state.active].layout.focus;
        assert!(rt.presented(&format!("caption-{id}")).is_some(), "{scene}: caption");
        assert!(rt.presented(footer).is_some(), "{scene}: {footer}");
    }
}

#[test]
fn the_docker_caption_names_the_context_and_counts_the_containers() {
    let rt = frame(scene_named("docker"));
    assert!(rt.presented("docker-context").is_some());
    assert!(rt.presented("docker-counts").is_some());
}

fn press(rt: &mut Runtime<State>, key: Key) {
    let ev = KeyEvent {
        key,
        mods: rune::Mods::default(),
    };
    rt.update(|s, tx| {
        on_key(s, &ev, tx);
    });
    rt.frame(0.1);
}

fn panes(rt: &Runtime<State>) -> usize {
    rt.state.tabs[rt.state.active].panes()
}

#[test]
fn return_installs_no_engine_until_one_is_picked() {
    let none_known = |s: &mut State| {
        let engine = crate::docker::Engine::Stopped {
            runtime: None,
            host: String::new(),
        };
        docker_scene(s, crate::docker::state(engine));
    };
    for scene in [scene_named("docker-missing"), none_known] {
        let mut rt = frame(scene);
        let before = panes(&rt);
        press(&mut rt, Key::Enter);
        rt.click("docker-get-engine");
        rt.frame(0.2);
        assert_eq!(panes(&rt), before, "nothing runs");
        assert!(rt.take_url_requests().is_empty());

        press(&mut rt, Key::Down);
        press(&mut rt, Key::Down);
        press(&mut rt, Key::Down);
        assert!(rt.presented("docker-install-OrbStack-command").is_some());
        press(&mut rt, Key::Enter);
        assert_eq!(panes(&rt), before + 1);
        let run = rt.state.tabs[rt.state.active].focused().argv.join(" ");
        assert!(
            run.contains("'/opt/homebrew/bin/brew' install --cask orbstack"),
            "the picked one: {run}"
        );
        assert_eq!(rt.state.docker.choice, None, "a second Return installs nothing");
    }
}

#[test]
fn a_click_picks_an_engine_and_return_gets_it() {
    let mut rt = frame(scene_named("docker-missing"));
    let before = panes(&rt);
    rt.click("docker-runtime-Kiri");
    rt.frame(0.1);
    assert_eq!(rt.state.docker.choice, Some(crate::docker::Runtime::Kiri));
    assert_eq!(panes(&rt), before, "picking runs nothing");
    press(&mut rt, Key::Enter);
    rt.frame(0.2);
    assert_eq!(panes(&rt), before + 1);
}

#[test]
fn without_homebrew_an_engine_leads_to_its_website() {
    let mut rt = frame(scene_named("docker-missing-nobrew"));
    let before = panes(&rt);
    assert!(rt.presented("docker-no-brew").is_some());
    assert!(
        rt.presented("docker-install-OrbStack-command").is_none(),
        "no brew command to copy"
    );
    press(&mut rt, Key::Enter);
    assert_eq!(panes(&rt), before, "nothing runs");
    assert_eq!(rt.take_url_requests(), ["https://orbstack.dev"]);
}

#[test]
fn loading_states_use_the_shared_template() {
    assert!(
        frame(scene_named("docker-checking"))
            .presented("docker-checking")
            .is_some()
    );
    assert!(git_frame("git-loading").presented("git-loading").is_some());
}

#[test]
fn without_tailscale_the_network_keeps_the_local_address() {
    let rt = frame(scene_named("tailscale-missing"));
    assert!(rt.presented("context-ip-tailscale").is_none());
    assert!(rt.presented("context-ip-local").is_some());
}
