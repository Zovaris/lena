//! Fixed containers for the snapshot scenes and tests.

use super::*;

#[cfg(any(test, feature = "tooling"))]
pub(super) fn sample_container(
    id: &str,
    name: &str,
    image: &str,
    status: Status,
    ports: &str,
    project: Option<&str>,
) -> Container {
    Container {
        id: format!("{id}{}", "0".repeat(64 - id.len())),
        name: project.map_or(name.to_string(), |p| format!("{p}-{name}-1")),
        image: image.into(),
        status,
        line: String::new(),
        ports: self::ports(ports),
        project: project.map(Into::into),
        service: project.map(|_| name.to_string()),
        config: project.map(|p| format!("/Users/me/Codes/{p}/compose.yaml")),
        dir: project.map(|p| format!("/Users/me/Codes/{p}")),
    }
}

/// A panel with nothing but `engine`, for the empty states' scenes.
#[cfg(any(test, feature = "tooling"))]
pub fn state(engine: Engine) -> Docker {
    Docker {
        engine: Some(engine),
        brew: Some(PathBuf::from("/opt/homebrew/bin/brew")),
        ..Docker::default()
    }
}

/// Fixed containers, stats and logs for the snapshot scene and tests.
#[cfg(any(test, feature = "tooling"))]
pub fn sample() -> Docker {
    let fm = Some("frogo-master");
    let cs = vec![
        sample_container(
            "3f9c2e1a7b04",
            "api",
            "frogo-api:dev",
            Status::Healthy,
            "0.0.0.0:8080->8080/tcp, :::8080->8080/tcp, 0.0.0.0:9229->9229/tcp",
            fm,
        ),
        sample_container(
            "8a1d0c33e9f2",
            "db",
            "postgres:16",
            Status::Running,
            "0.0.0.0:5432->5432/tcp",
            fm,
        ),
        sample_container(
            "51b7e4d2a0c8",
            "redis",
            "redis:7-alpine",
            Status::Running,
            "0.0.0.0:6379->6379/tcp",
            fm,
        ),
        sample_container("c04e9a7f1b36", "worker", "frogo-worker:dev", Status::Exited(1), "", fm),
        sample_container(
            "7d2f8b6c4e10",
            "web",
            "sephiro-web:latest",
            Status::Restarting,
            "",
            Some("sephiro"),
        ),
        sample_container(
            "e6a3c9d1f582",
            "minio",
            "minio/minio",
            Status::Running,
            "0.0.0.0:9000-9001->9000-9001/tcp",
            Some("sephiro"),
        ),
        sample_container("2b8e5f0a9d47", "pg-scratch", "postgres:15", Status::Exited(0), "", None),
    ];
    let mut d = Docker {
        engine: Some(Engine::Ready {
            context: "desktop-linux".into(),
        }),
        here: Some(PathBuf::from("/Users/me/Codes/frogo-master")),
        ..Docker::default()
    };
    let st = |cpu: f32, mib: u64| Stats {
        cpu,
        mem: mib << 20,
        limit: 768 << 20,
    };
    d.stats = HashMap::from([
        ("frogo-master-api-1".to_string(), st(2.1, 184)),
        ("frogo-master-db-1".to_string(), st(0.4, 96)),
        ("frogo-master-redis-1".to_string(), st(0.1, 12)),
        ("sephiro-web-1".to_string(), st(38.2, 140)),
        ("sephiro-minio-1".to_string(), st(0.3, 88)),
    ]);
    d.set_containers(cs);
    d.detail = Some(Detail {
        id: d.selected.clone().unwrap_or_default(),
        env: 14,
        mounts: vec![
            "~/Codes/frogo-master/src → /app/src".into(),
            "frogo-master_node_modules → /app/node_modules (volume)".into(),
        ],
        started: Some("2026-12-17 18:52:40".into()),
    });
    d.push_logs(
        [
            "21:04:11 info  listening on :8080",
            "21:04:11 info  db connected pool=10 host=db:5432",
            "21:04:12 info  GET  /health 200 2ms",
            "21:05:40 info  POST /api/invoices/8841/finalize 200 64ms",
            "21:06:03 info  GET  /api/session 304 4ms",
            "21:06:48 warn  POST /api/invoices 422 12ms",
            "21:06:48 error ZodError: lines[0].quantity must be positive",
            "21:06:48 error     at parseInvoice (src/billing/invoice.ts:21:9)",
            "21:07:02 info  GET  /api/invoices 200 18ms",
            "21:07:02 info  GET  /api/invoices/8841 200 9ms",
            "21:07:10 info  queue: 2 jobs waiting, worker offline since=21:04:02",
            "21:07:31 info  GET  /health 200 1ms",
        ]
        .map(String::from),
    );
    d
}
