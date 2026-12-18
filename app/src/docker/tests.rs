use super::*;

const PS: &str = r#"{"Command":"\"docker-entrypoint.s…\"","CreatedAt":"2026-12-17 18:52:40 +0000 UTC","ID":"3f9c2e1a7b04aa","Image":"frogo-api:dev","Labels":"com.docker.compose.project=frogo,com.docker.compose.service=api,com.docker.compose.project.config_files=/w/frogo/compose.yaml,/w/frogo/compose.dev.yaml,com.docker.compose.project.working_dir=/w/frogo","Names":"frogo-api-1","Ports":"0.0.0.0:8080->8080/tcp, :::8080->8080/tcp, 9229/tcp","State":"running","Status":"Up 2 hours (healthy)"}
{"ID":"c04e9a7f1b36","Image":"frogo-worker:dev","Labels":"com.docker.compose.project=frogo,com.docker.compose.service=worker","Names":"frogo-worker-1","Ports":"","State":"exited","Status":"Exited (137) 5 minutes ago"}
not json
{"ID":"2b8e5f0a9d47","Image":"postgres:15","Labels":"","Names":"pg-scratch","Ports":"","State":"exited","Status":"Exited (0) 2 days ago"}
{"ID":"7d2f","Image":"x","Labels":"","Names":"web","Ports":"0.0.0.0:9000-9001->9000-9001/tcp","State":"restarting","Status":"Restarting (1) 3 seconds ago"}"#;

#[test]
fn ps_lines_parse_into_containers() {
    let cs = parse_ps(PS);
    assert_eq!(cs.len(), 4, "the line that is not JSON is skipped");
    let api = &cs[0];
    assert_eq!(
        (api.name.as_str(), api.label(), api.status),
        ("frogo-api-1", "api", Status::Healthy)
    );
    assert_eq!(api.project.as_deref(), Some("frogo"));
    assert_eq!(
        api.config.as_deref(),
        Some("/w/frogo/compose.yaml,/w/frogo/compose.dev.yaml")
    );
    assert_eq!(api.dir.as_deref(), Some("/w/frogo"));
    assert_eq!(api.short_id(), "3f9c2e1a7b04");
    assert_eq!(
        api.ports,
        [
            Port {
                host: Some("8080".into()),
                open: Some(8080),
                target: "8080/tcp".into()
            },
            Port {
                host: None,
                open: None,
                target: "9229/tcp".into()
            },
        ]
    );
    assert_eq!(cs[1].status, Status::Exited(137));
    assert_eq!(cs[1].status.word(), "exited 137");
    assert_eq!(cs[2].status.word(), "stopped");
    assert!(cs[2].project.is_none() && !cs[2].status.up());
    assert_eq!(cs[3].status, Status::Restarting);
    assert_eq!(cs[3].ports[0].open, Some(9000));
    assert_eq!(cs[3].ports[0].host.as_deref(), Some("9000-9001"));
}

#[test]
fn stats_parse_percent_and_sizes() {
    let out = r#"{"BlockIO":"0B / 0B","CPUPerc":"2.10%","Container":"3f9c","ID":"3f9c","MemPerc":"23.9%","MemUsage":"184MiB / 768MiB","Name":"frogo-api-1","NetIO":"1kB / 0B","PIDs":"11"}
{"CPUPerc":"0.00%","MemUsage":"1.5GiB / 7.6GiB","Name":"db"}"#;
    let st = parse_stats(out);
    assert_eq!(st["frogo-api-1"].cpu, 2.1);
    assert_eq!(st["frogo-api-1"].mem, 184 << 20);
    assert_eq!(st["frogo-api-1"].limit, 768 << 20);
    assert_eq!(st["db"].mem, (1.5 * 1024.0 * 1024.0 * 1024.0) as u64);
    assert_eq!(bytes("512kB"), Some(512_000));
    assert_eq!(bytes("0B"), Some(0));
    assert_eq!(bytes("lots"), None);
}

#[test]
fn inspect_counts_the_environment_and_names_the_mounts() {
    let out = r#"[{"Id":"abc","State":{"StartedAt":"2026-12-17T18:52:40.123Z"},"Config":{"Env":["A=1","B=2","PATH=/bin"]},
            "Mounts":[{"Type":"bind","Source":"/Users/me/w/src","Destination":"/app/src"},
                      {"Type":"volume","Name":"data","Source":"/var/lib/docker/volumes/data/_data","Destination":"/data"}]}]"#;
    let d = parse_inspect(out, Some(Path::new("/Users/me"))).unwrap();
    assert_eq!(d.env, 3);
    assert_eq!(d.mounts, ["~/w/src → /app/src", "data → /data (volume)"]);
    assert_eq!(d.started.as_deref(), Some("2026-12-17 18:52:40"));
    assert!(parse_inspect("[]", None).is_none());
}

#[test]
fn groups_put_this_folders_project_first_and_no_project_last() {
    let cs = sample().containers;
    let gs = groups(&cs, Some(Path::new("/Users/me/Codes/frogo-master/app")));
    let names: Vec<_> = gs.iter().map(|g| g.project.as_deref()).collect();
    assert_eq!(names, [Some("frogo-master"), Some("sephiro"), None]);
    assert!(gs[0].here && !gs[1].here && !gs[2].here);
    let labels: Vec<_> = gs[0].items.iter().map(|&i| cs[i].label()).collect();
    assert_eq!(labels, ["api", "db", "redis", "worker"]);
    let gs = groups(&cs, Some(Path::new("/tmp")));
    assert_eq!(
        gs.iter().map(|g| g.project.as_deref()).collect::<Vec<_>>(),
        [Some("frogo-master"), Some("sephiro"), None]
    );
    assert!(gs.iter().all(|g| !g.here));
}

#[test]
fn the_engine_is_missing_stopped_or_ready() {
    assert_eq!(engine(&Probe::default()), Engine::Missing);
    let stopped = |context: &str, host: &str, installed: Vec<Runtime>| {
        engine(&Probe {
            cli: true,
            context: context.into(),
            host: host.into(),
            server: false,
            installed,
        })
    };
    let runtime_of = |e: Engine| match e {
        Engine::Stopped { runtime, .. } => runtime,
        e => panic!("{e:?}"),
    };
    assert_eq!(
        runtime_of(stopped(
            "orbstack",
            "unix:///Users/me/.orbstack/run/docker.sock",
            vec![]
        )),
        Some(Runtime::OrbStack)
    );
    assert_eq!(runtime_of(stopped("kiri", "", vec![])), Some(Runtime::Kiri));
    assert_eq!(
        runtime_of(stopped("default", "unix:///Users/me/.kiri/run/docker.sock", vec![])),
        Some(Runtime::Kiri)
    );
    assert_eq!(
        runtime_of(stopped("desktop-linux", "", vec![])),
        Some(Runtime::DockerDesktop)
    );
    assert_eq!(
        runtime_of(stopped("rancher-desktop", "", vec![])),
        Some(Runtime::Rancher)
    );
    assert_eq!(runtime_of(stopped("colima", "", vec![])), Some(Runtime::Colima));
    assert_eq!(
        runtime_of(stopped(
            "default",
            "unix:///var/run/docker.sock",
            vec![Runtime::OrbStack]
        )),
        Some(Runtime::OrbStack)
    );
    assert_eq!(
        runtime_of(stopped("default", "unix:///var/run/docker.sock", vec![])),
        None
    );
    let ready = engine(&Probe {
        cli: true,
        context: "orbstack".into(),
        server: true,
        ..Probe::default()
    });
    assert_eq!(
        ready,
        Engine::Ready {
            context: "orbstack".into()
        }
    );
    assert_eq!(Runtime::Kiri.start(), "open -a 'Kiri'");
    assert_eq!(Runtime::Colima.start(), "colima start");
}

#[test]
fn the_selection_survives_a_refresh_and_moves_on_when_its_container_goes() {
    let mut d = sample();
    assert_eq!(
        d.current().map(Container::label),
        Some("api"),
        "the first in this folder"
    );
    d.step(1);
    assert_eq!(d.current().map(Container::label), Some("db"));
    d.push_logs(["a".to_string()]);
    let cs = d.containers.clone();
    d.set_containers(cs.clone());
    assert_eq!(d.current().map(Container::label), Some("db"));
    assert_eq!(d.logs, ["a"], "the same container keeps its logs");
    d.set_containers(cs.into_iter().filter(|c| c.label() != "db").collect());
    assert_eq!(d.current().map(Container::label), Some("api"));
    assert!(d.logs.is_empty() && d.following);
    d.step(-5);
    assert_eq!(d.current().map(Container::label), Some("api"));
    d.step(100);
    assert_eq!(d.current().map(Container::label), Some("pg-scratch"));
}

#[test]
fn logs_keep_the_latest_lines_and_filter_by_search() {
    let mut d = Docker::default();
    d.push_logs((0..LOG_LINES + 10).map(|i| format!("line {i}")));
    assert_eq!(d.logs.len(), LOG_LINES);
    assert_eq!(d.logs[0], "line 10");
    d.search = "LINE 500".into();
    d.refilter();
    assert_eq!(
        d.shown.iter().map(|&i| d.logs[i].as_str()).collect::<Vec<_>>(),
        [
            "line 500",
            "line 5000",
            "line 5001",
            "line 5002",
            "line 5003",
            "line 5004",
            "line 5005",
            "line 5006",
            "line 5007",
            "line 5008",
            "line 5009"
        ]
    );
}

#[test]
fn only_removing_and_compose_down_ask_first() {
    let mut d = sample();
    assert_eq!(d.toggle_op(), Some(Op::Stop(d.selected.clone().unwrap())));
    d.step(3);
    assert_eq!(d.current().map(Container::label), Some("worker"));
    assert!(matches!(d.toggle_op(), Some(Op::Start(_))));
    ask_remove(&mut d);
    assert!(matches!(&d.confirm, Some(Confirm::Remove { name, .. }) if name == "frogo-master-worker-1"));
    assert!(matches!(d.confirmed(), Some(Op::Remove(_))));
    assert!(d.confirm.is_none() && d.confirmed().is_none());
    d.confirm = Some(Confirm::Down {
        project: "frogo-master".into(),
    });
    assert_eq!(d.confirmed().unwrap().args(), ["compose", "-p", "frogo-master", "down"]);
    let up = d.up_op().unwrap().args();
    assert_eq!(
        up,
        [
            "compose",
            "-p",
            "frogo-master",
            "-f",
            "/Users/me/Codes/frogo-master/compose.yaml",
            "--project-directory",
            "/Users/me/Codes/frogo-master",
            "up",
            "-d"
        ]
    );
}
