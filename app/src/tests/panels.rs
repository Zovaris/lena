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

#[test]
fn docker_missing_offers_one_primary_install_and_check_again() {
    let rt = frame(scene_named("docker-missing"));
    assert!(rt.presented("docker-install-run").is_some());
    assert!(rt.presented("docker-check").is_some());
    for r in crate::docker::Runtime::INSTALL {
        assert!(rt.presented(&format!("docker-install-{}-command", r.name())).is_some());
        assert!(
            rt.presented(&format!("docker-install-{}-run", r.name())).is_none(),
            "one run button only"
        );
    }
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
