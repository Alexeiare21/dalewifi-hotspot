//! Contadores por dispositivo, con conjuntos de nftables que suman bytes por dirección.
use crate::{lock, nat, Res};
use std::{
    collections::HashMap,
    net::Ipv4Addr,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc, Mutex,
    },
    time::Duration,
};

pub const TABLE: &str = "ip dalewifi_uso";

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Count {
    pub down: u64,
    pub up: u64,
}

pub type Counts = Arc<Mutex<HashMap<Ipv4Addr, Count>>>;

pub struct Meter {
    pub counts: Counts,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

fn rules(gateway: Ipv4Addr, dev: &str) -> String {
    let [a, b, c, _] = gateway.octets();
    let net = format!("{a}.{b}.{c}.0/24");
    format!(
        "set sube {{ type ipv4_addr; size 512; flags dynamic; }}\n\
         set baja {{ type ipv4_addr; size 512; flags dynamic; }}\n\
         chain entra {{ type filter hook prerouting priority raw; policy accept;\n\
         iifname \"{dev}\" ip saddr {net} add @sube {{ ip saddr counter }}\n}}\n\
         chain sale {{ type filter hook postrouting priority 300; policy accept;\n\
         oifname \"{dev}\" ip daddr {net} ip daddr != {a}.{b}.{c}.255 add @baja {{ ip daddr counter }}\n}}\n"
    )
}

fn parse(json: &str) -> Option<HashMap<Ipv4Addr, Count>> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let mut out: HashMap<Ipv4Addr, Count> = HashMap::new();
    for s in v["nftables"].as_array()?.iter().map(|x| &x["set"]) {
        for e in s["elem"].as_array().into_iter().flatten().map(|e| &e["elem"]) {
            let (Some(ip), Some(n)) = (e["val"].as_str().and_then(|i| i.parse().ok()), e["counter"]["bytes"].as_u64()) else { continue };
            let c = out.entry(ip).or_default();
            if s["name"] == "sube" {
                c.up = n;
            } else {
                c.down = n;
            }
        }
    }
    Some(out)
}

impl Meter {
    pub fn start(gateway: Ipv4Addr, dev: &str, _mac: &[u8]) -> Res<Meter> {
        nat::table(TABLE, &rules(gateway, dev)).map_err(|e| format!("Medidor de tráfico: {e}"))?;
        let counts = Counts::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (c, f) = (counts.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            while !f.load(Relaxed) {
                if let Some(m) = nat::run("nft", &["-j", "list", "table", "ip", "dalewifi_uso"]).ok().and_then(|t| parse(&t)) {
                    *lock(&c) = m;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        Ok(Meter { counts, stop, thread: Some(thread) })
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        nat::drop_table(TABLE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lee_los_contadores() {
        let t = r#"{"nftables":[{"metainfo":{"version":"1.0.9"}},{"table":{"family":"ip","name":"dalewifi_uso"}},
          {"set":{"family":"ip","name":"sube","elem":[{"elem":{"val":"192.168.137.10","counter":{"packets":3,"bytes":180}}}]}},
          {"set":{"family":"ip","name":"baja","elem":[{"elem":{"val":"192.168.137.10","counter":{"packets":9,"bytes":9000}}}]}}]}"#;
        assert_eq!(parse(t).unwrap()[&Ipv4Addr::new(192, 168, 137, 10)], Count { down: 9000, up: 180 });
        assert!(parse("").is_none());
    }
}
