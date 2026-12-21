//! The NetworkManager backend following a NetworkManager that changes under it: resume on
//! another network (with the signal storm a resume brings), NetworkManager failing and
//! coming back with new object paths, the Wi-Fi device going and coming, Wi-Fi off / on, a
//! connection lost and regained, and the scan the Wi-Fi list asks for. The mock is a
//! NetworkManager whose objects read a shared, mutable `World`, served over a private
//! peer-to-peer connection (no bus, nothing of the machine is touched).
//!
//! Every state the service publishes is checked for the one contradiction the tile and the
//! list must never show: "not connected" next to a row marked connected.

use std::{
    collections::HashMap,
    fs,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use async_channel::Receiver;
use ashd_svc_network::{Handle, LinkStatus, NetworkState, NmMode, Options, Paths, start_with};
use zbus::{
    Connection,
    connection::Builder,
    fdo, interface,
    zvariant::{OwnedObjectPath, Value},
};

const NM: &str = "/org/freedesktop/NetworkManager";
const DEV_A: &str = "/org/freedesktop/NetworkManager/Devices/2";
/// The Wi-Fi device after NetworkManager restarted / the device was re-added.
const DEV_B: &str = "/org/freedesktop/NetworkManager/Devices/7";
const PROPS: &str = "org.freedesktop.DBus.Properties";

fn ap_path(n: usize) -> String {
    format!("/org/freedesktop/NetworkManager/AccessPoint/{n}")
}

fn ac_path(n: usize) -> String {
    format!("/org/freedesktop/NetworkManager/ActiveConnection/{n}")
}

fn op(p: &str) -> OwnedObjectPath {
    OwnedObjectPath::try_from(p).unwrap()
}

#[derive(Clone)]
struct ApSpec {
    ssid: Vec<u8>,
    strength: u8,
    rsn: u32,
    freq: u32,
}

#[derive(Default)]
struct World {
    devices: Vec<String>,
    /// Device path → (state, active connection path or "/").
    dev: HashMap<String, (u32, String)>,
    /// Device path → access point paths.
    aps_of: HashMap<String, Vec<String>>,
    active_ap: String,
    last_scan: i64,
    aps: HashMap<String, ApSpec>,
    /// Active connection path → (id, uuid).
    actives: HashMap<String, (String, String)>,
    wireless_enabled: bool,
    /// Signals to emit while answering the next `AccessPoints` read (before the reply).
    storm_on_read: usize,
    log: Vec<String>,
}

type W = Arc<Mutex<World>>;

impl World {
    fn check(&mut self, what: &str) -> fdo::Result<()> {
        self.log.push(format!("read {what}"));
        Ok(())
    }
}

struct Manager(W);

#[interface(name = "org.freedesktop.NetworkManager")]
impl Manager {
    #[zbus(property)]
    fn connectivity(&self) -> fdo::Result<u32> {
        self.0.lock().unwrap().check("Connectivity")?;
        Ok(4)
    }
    #[zbus(property)]
    fn wireless_enabled(&self) -> fdo::Result<bool> {
        let mut w = self.0.lock().unwrap();
        w.check("WirelessEnabled")?;
        Ok(w.wireless_enabled)
    }
    #[zbus(property)]
    fn devices(&self) -> fdo::Result<Vec<OwnedObjectPath>> {
        let mut w = self.0.lock().unwrap();
        w.check("Devices")?;
        Ok(w.devices.iter().map(|p| op(p)).collect())
    }
}

/// Keeps the manager's node (and with it every child object) alive while the manager
/// interface is taken away.
struct Placeholder;

#[interface(name = "org.ashd.test.Placeholder")]
impl Placeholder {}

struct SettingsRoot;

#[interface(name = "org.freedesktop.NetworkManager.Settings")]
impl SettingsRoot {
    fn list_connections(&self) -> Vec<OwnedObjectPath> {
        Vec::new()
    }
}

struct Device {
    w: W,
    path: &'static str,
}

impl Device {
    fn get(&self) -> fdo::Result<(u32, String)> {
        let mut w = self.w.lock().unwrap();
        w.check("Device")?;
        w.dev.get(self.path).cloned().ok_or_else(|| fdo::Error::UnknownObject(self.path.into()))
    }
}

#[interface(name = "org.freedesktop.NetworkManager.Device")]
impl Device {
    #[zbus(property, name = "Interface")]
    fn ifname(&self) -> fdo::Result<String> {
        self.get().map(|_| "wlan0".into())
    }
    #[zbus(property)]
    fn device_type(&self) -> fdo::Result<u32> {
        self.get().map(|_| 2)
    }
    #[zbus(property)]
    fn state(&self) -> fdo::Result<u32> {
        self.get().map(|d| d.0)
    }
    #[zbus(property)]
    fn active_connection(&self) -> fdo::Result<OwnedObjectPath> {
        self.get().map(|d| op(&d.1))
    }
}

struct Wireless {
    w: W,
    path: &'static str,
    conn: Arc<OnceLock<Connection>>,
}

#[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl Wireless {
    fn request_scan(&self, _options: HashMap<String, zbus::zvariant::OwnedValue>) {
        self.w.lock().unwrap().log.push("RequestScan".into());
    }
    #[zbus(property)]
    async fn access_points(&self) -> fdo::Result<Vec<OwnedObjectPath>> {
        let (paths, storm) = {
            let mut w = self.w.lock().unwrap();
            w.check("AccessPoints")?;
            let storm = std::mem::take(&mut w.storm_on_read);
            (w.aps_of.get(self.path).cloned().unwrap_or_default(), storm)
        };
        // What a resume looks like on the wire: a burst of property changes (strengths,
        // states, addresses) arriving while the client waits for this very reply.
        if storm > 0 {
            let conn = self.conn.get().expect("server connection").clone();
            for i in 0..storm {
                let _ = changed(&conn, &ap_path(1 + i % 5), "org.freedesktop.NetworkManager.AccessPoint").await;
            }
        }
        Ok(paths.iter().map(|p| op(p)).collect())
    }
    #[zbus(property)]
    fn active_access_point(&self) -> fdo::Result<OwnedObjectPath> {
        let mut w = self.w.lock().unwrap();
        w.check("ActiveAccessPoint")?;
        Ok(op(&w.active_ap))
    }
    #[zbus(property)]
    fn last_scan(&self) -> fdo::Result<i64> {
        let mut w = self.w.lock().unwrap();
        w.check("LastScan")?;
        Ok(w.last_scan)
    }
}

struct Ap {
    w: W,
    path: String,
}

impl Ap {
    fn get(&self) -> fdo::Result<ApSpec> {
        let mut w = self.w.lock().unwrap();
        w.check("AccessPoint")?;
        w.aps.get(&self.path).cloned().ok_or_else(|| fdo::Error::UnknownObject(self.path.clone()))
    }
}

#[interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl Ap {
    #[zbus(property)]
    fn ssid(&self) -> fdo::Result<Vec<u8>> {
        self.get().map(|a| a.ssid)
    }
    #[zbus(property)]
    fn strength(&self) -> fdo::Result<u8> {
        self.get().map(|a| a.strength)
    }
    #[zbus(property)]
    fn flags(&self) -> fdo::Result<u32> {
        self.get().map(|a| u32::from(a.rsn != 0))
    }
    #[zbus(property)]
    fn wpa_flags(&self) -> u32 {
        0
    }
    #[zbus(property)]
    fn rsn_flags(&self) -> fdo::Result<u32> {
        self.get().map(|a| a.rsn)
    }
    #[zbus(property)]
    fn frequency(&self) -> fdo::Result<u32> {
        self.get().map(|a| a.freq)
    }
}

struct ActiveConn {
    w: W,
    path: String,
}

impl ActiveConn {
    fn get(&self) -> fdo::Result<(String, String)> {
        let mut w = self.w.lock().unwrap();
        w.check("Active")?;
        w.actives.get(&self.path).cloned().ok_or_else(|| fdo::Error::UnknownObject(self.path.clone()))
    }
}

#[interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
impl ActiveConn {
    #[zbus(property)]
    fn id(&self) -> fdo::Result<String> {
        self.get().map(|a| a.0)
    }
    #[zbus(property)]
    fn uuid(&self) -> fdo::Result<String> {
        self.get().map(|a| a.1)
    }
}

/// `PropertiesChanged` of `iface` at `path` (the service only cares that something changed).
async fn changed(conn: &Connection, path: &str, iface: &str) -> zbus::Result<()> {
    let props: HashMap<&str, Value<'_>> = HashMap::new();
    conn.emit_signal(None::<zbus::names::BusName<'_>>, path, PROPS, "PropertiesChanged", &(iface, props, Vec::<&str>::new())).await
}

// ── worlds ────────────────────────────────────────────────────────────────────

fn secured(ssid: &[u8], strength: u8, freq: u32) -> ApSpec {
    ApSpec { ssid: ssid.to_vec(), strength, rsn: 0x100, freq }
}

/// At home before the lid closed: on SVETA, four neighbours.
fn home(w: &mut World, dev: &str) {
    w.devices = vec![dev.into()];
    w.dev = HashMap::from([(dev.to_string(), (100, ac_path(1)))]);
    w.actives = HashMap::from([(ac_path(1), ("SVETA".to_string(), "u-sveta".to_string()))]);
    let list = [("SVETA", 100), ("WIFI-1806", 40), ("SILK_914755", 35), ("Zurab iremadze", 30), ("SILK_88152C", 20)];
    w.aps = list.iter().enumerate().map(|(i, (s, st))| (ap_path(1 + i), secured(s.as_bytes(), *st, 2437))).collect();
    w.aps_of = HashMap::from([(dev.to_string(), (1..=list.len()).map(ap_path).collect())]);
    w.active_ap = ap_path(1);
    w.wireless_enabled = true;
    w.last_scan = 100;
}

/// In the café after the resume: other access point objects, another active connection,
/// hidden networks and one network on three access points.
fn cafe(w: &mut World, dev: &str) {
    w.devices = vec![dev.into()];
    w.dev = HashMap::from([(dev.to_string(), (100, ac_path(2)))]);
    w.actives = HashMap::from([(ac_path(2), ("cafe-15".to_string(), "u-cafe".to_string()))]);
    let list: Vec<(&[u8], u8)> = vec![
        (b"cafe-15", 87),
        (b"cafe-15", 60),
        (b"cafe-15", 31),
        (b"", 70),
        (b"\0\0\0\0\0\0\0\0", 66),
        (b"Kitchen Printer DIRECT-7F-HP OfficeJet", 52),
        (b"TP-Link_5G_9A3C", 49),
        (b"Galaxy A52 hotspot", 44),
        (b"MegaFon_Home_2.4", 30),
        (b"guest", 12),
    ];
    w.aps = list.iter().enumerate().map(|(i, (s, st))| (ap_path(11 + i), secured(s, *st, 5180))).collect();
    w.aps_of = HashMap::from([(dev.to_string(), (11..11 + list.len()).map(ap_path).collect())]);
    // Associated with the middle one of the three.
    w.active_ap = ap_path(12);
    w.wireless_enabled = true;
    w.last_scan = 200;
}

// ── fixture ───────────────────────────────────────────────────────────────────

struct Kernel {
    paths: Paths,
    addrs: Arc<Mutex<ashd_svc_network::Addrs>>,
}

impl Kernel {
    /// wlan0 associated with an address and the default route, or not.
    fn wifi_up(&self, up: bool) {
        let d = self.paths.sys_net.join("wlan0");
        fs::write(d.join("operstate"), if up { "up\n" } else { "down\n" }).unwrap();
        fs::write(d.join("carrier"), if up { "1\n" } else { "0\n" }).unwrap();
        let head = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n";
        let route = if up { "wlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n" } else { "" };
        fs::write(&self.paths.proc_route, format!("{head}{route}")).unwrap();
        *self.addrs.lock().unwrap() = if up { vec![("wlan0".into(), "192.168.1.77".parse().unwrap(), 24)] } else { vec![] };
    }
}

struct Fixture {
    server: Connection,
    world: W,
    kernel: Kernel,
    rx: Receiver<NetworkState>,
    handle: Handle,
    _dir: tempfile::TempDir,
}

impl Fixture {
    fn new(setup: impl FnOnce(&mut World)) -> Self {
        let world: W = W::default();
        setup(&mut world.lock().unwrap());
        let conn_cell: Arc<OnceLock<Connection>> = Arc::default();
        let (a, b) = UnixStream::pair().unwrap();
        let (server, client) = smol::block_on(async {
            let mut builder = Builder::async_io_unix_stream(a)
                .server(zbus::Guid::generate())
                .unwrap()
                .p2p()
                .serve_at(NM, Manager(world.clone()))
                .unwrap()
                .serve_at(NM, Placeholder)
                .unwrap()
                .serve_at("/org/freedesktop/NetworkManager/Settings", SettingsRoot)
                .unwrap();
            for dev in [DEV_A, DEV_B] {
                builder = builder
                    .serve_at(dev, Device { w: world.clone(), path: dev })
                    .unwrap()
                    .serve_at(dev, Wireless { w: world.clone(), path: dev, conn: conn_cell.clone() })
                    .unwrap();
            }
            for n in 1..=30 {
                builder = builder.serve_at(ap_path(n), Ap { w: world.clone(), path: ap_path(n) }).unwrap();
            }
            for n in 1..=4 {
                builder = builder.serve_at(ac_path(n), ActiveConn { w: world.clone(), path: ac_path(n) }).unwrap();
            }
            let server = builder.build();
            let client = Builder::async_io_unix_stream(b).p2p().build();
            let (s, c) = smol::future::zip(server, client).await;
            (s.unwrap(), c.unwrap())
        });
        conn_cell.set(server.clone()).unwrap();

        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        let d = paths.sys_net.join("wlan0");
        for sub in ["device", "wireless"] {
            fs::create_dir_all(d.join(sub)).unwrap();
        }
        for (f, c) in [("type", "1"), ("mtu", "1500"), ("carrier_up_count", "1")] {
            fs::write(d.join(f), format!("{c}\n")).unwrap();
        }
        fs::create_dir_all(paths.proc_route.parent().unwrap()).unwrap();
        let kernel = Kernel { paths: Paths::under(dir.path()), addrs: Arc::default() };
        kernel.wifi_up(true);
        let addrs = kernel.addrs.clone();
        let (handle, rx) = start_with(Options {
            paths,
            addrs: Some(Box::new(move || addrs.lock().unwrap().clone())),
            usage_file: None::<PathBuf>,
            nm: NmMode::Connection(client),
            fake_commands: false,
            mock: None,
            safe_apply: Duration::from_secs(15),
        });
        Fixture { server, world, kernel, rx, handle, _dir: dir }
    }

    fn set(&self, f: impl FnOnce(&mut World)) {
        f(&mut self.world.lock().unwrap());
    }

    /// NetworkManager announces a change on `path`.
    fn announce(&self, path: &str, iface: &str) {
        smol::block_on(changed(&self.server, path, iface)).unwrap();
    }

    /// NetworkManager stops answering (its manager interface is gone: every snapshot read
    /// fails with `UnknownInterface`) / answers again.
    fn nm_gone(&self, gone: bool) {
        smol::block_on(async {
            let os = self.server.object_server();
            if gone {
                os.remove::<Manager, _>(NM).await.unwrap();
            } else {
                assert!(os.at(NM, Manager(self.world.clone())).await.unwrap());
            }
        });
    }

    fn count(&self, what: &str) -> usize {
        self.world.lock().unwrap().log.iter().filter(|l| l.as_str() == what).count()
    }

    /// The first published state that satisfies `pred`, and how long it took.
    fn wait(&self, what: &str, limit: Duration, pred: impl Fn(&NetworkState) -> bool) -> (NetworkState, Duration) {
        let start = Instant::now();
        let s = smol::block_on(smol::future::or(
            async {
                loop {
                    match self.rx.recv().await {
                        Ok(s) => {
                            consistent(&s);
                            if pred(&s) {
                                return s;
                            }
                        }
                        Err(_) => panic!("state channel closed waiting for {what}"),
                    }
                }
            },
            async {
                smol::Timer::after(limit).await;
                panic!("no state with {what} within {limit:?}")
            },
        ));
        (s, start.elapsed())
    }
}

/// The tile and the list agree: never "not connected" next to a row marked connected.
fn consistent(s: &NetworkState) {
    let Some(w) = s.wifi.as_ref() else { return };
    if let Some(a) = w.active() {
        assert!(
            !matches!(s.status(), LinkStatus::Unplugged | LinkStatus::Disconnected),
            "tile says {:?} / {:?} while the list says {} is connected",
            s.tile_title(),
            s.tile_subtitle(),
            a.ssid
        );
    }
}

fn active_ssid(s: &NetworkState) -> Option<&str> {
    s.wifi.as_ref().and_then(|w| w.active()).map(|a| a.ssid.as_str())
}

fn ssids(s: &NetworkState) -> Vec<&str> {
    s.wifi.as_ref().map(|w| w.aps.iter().map(|a| a.ssid.as_str()).collect()).unwrap_or_default()
}

/// "Within about a second": generous for a loaded test machine, far below "never".
const PROMPT: Duration = Duration::from_secs(2);

fn at_home() -> Fixture {
    let f = Fixture::new(|w| home(w, DEV_A));
    let (s, _) = f.wait("home: SVETA connected", Duration::from_secs(10), |s| active_ssid(s) == Some("SVETA"));
    assert_eq!(s.tile_title(), "Wi-Fi");
    assert!(s.tile_subtitle().starts_with("SVETA · "), "{}", s.tile_subtitle());
    assert_eq!(ssids(&s).len(), 5);
    f
}

// ── tests ─────────────────────────────────────────────────────────────────────

#[test]
fn resume_on_another_network_during_a_signal_storm() {
    let f = at_home();
    // The lid opens in the café: NetworkManager has new access points and a new active
    // connection, and while the service reads them a burst of 64 signals arrives (more
    // than a signal queue of 32).
    f.set(|w| {
        cafe(w, DEV_A);
        w.storm_on_read = 64;
    });
    f.announce(DEV_A, "org.freedesktop.NetworkManager.Device.Wireless");
    let (s, took) = f.wait("the café network", PROMPT, |s| active_ssid(s) == Some("cafe-15"));
    assert!(s.tile_subtitle().starts_with("cafe-15 · 5 GHz"), "{}", s.tile_subtitle());
    // One row per network, no hidden ones, nothing left of home.
    assert_eq!(ssids(&s), vec!["cafe-15", "Kitchen Printer DIRECT-7F-HP OfficeJet", "TP-Link_5G_9A3C", "Galaxy A52 hotspot", "MegaFon_Home_2.4", "guest"]);
    assert_eq!(s.wifi.as_ref().unwrap().aps[0].strength, 87, "the network's best signal");
    eprintln!("resume → café state after {took:?}");

    // And it keeps following (the loop is alive, not stuck behind the storm).
    f.set(|w| w.aps.get_mut(&ap_path(16)).unwrap().strength = 95);
    f.announce(&ap_path(16), "org.freedesktop.NetworkManager.AccessPoint");
    f.wait("a strength change after the storm", PROMPT, |s| s.wifi.as_ref().is_some_and(|w| w.aps.iter().any(|a| a.strength == 95)));
}

#[test]
fn networkmanager_failing_then_back_with_new_objects() {
    let f = at_home();
    // NetworkManager stops answering (restart): every read fails for a while.
    f.nm_gone(true);
    f.announce(DEV_A, "org.freedesktop.NetworkManager.Device");
    std::thread::sleep(Duration::from_millis(1600));
    // The service keeps trying, but every 500 ms, not in a tight loop: no reads reach the
    // other objects while the manager is gone, and the last good picture stays up.
    let before = f.world.lock().unwrap().log.len();
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(f.world.lock().unwrap().log.len(), before, "nothing but the manager is read while it is gone");
    // Back, with all object paths new (device re-numbered, other access points), and
    // without announcing anything: the retry finds it.
    f.set(|w| cafe(w, DEV_B));
    f.nm_gone(false);
    let (s, took) = f.wait("state after NetworkManager came back", PROMPT, |s| active_ssid(s) == Some("cafe-15"));
    assert_eq!(s.wifi.as_ref().unwrap().device, "wlan0");
    eprintln!("NetworkManager back → state after {took:?}");
}

#[test]
fn wifi_device_removed_and_added_again() {
    let f = at_home();
    f.set(|w| w.devices.clear());
    f.kernel.wifi_up(false);
    f.announce(NM, "org.freedesktop.NetworkManager");
    let (s, _) = f.wait("no Wi-Fi device", PROMPT, |s| s.wifi.is_none());
    assert_eq!(s.tile_subtitle(), "not connected");

    f.set(|w| cafe(w, DEV_B));
    f.kernel.wifi_up(true);
    f.announce(NM, "org.freedesktop.NetworkManager");
    let (s, took) = f.wait("the device is back", PROMPT, |s| active_ssid(s) == Some("cafe-15"));
    assert_eq!(s.status(), LinkStatus::Connected);
    eprintln!("device re-added → state after {took:?}");
}

#[test]
fn wifi_off_and_on() {
    let f = at_home();
    f.set(|w| {
        w.wireless_enabled = false;
        w.dev.insert(DEV_A.into(), (20, "/".into()));
        w.active_ap = "/".into();
        w.aps_of.insert(DEV_A.into(), vec![]);
    });
    f.kernel.wifi_up(false);
    f.announce(NM, "org.freedesktop.NetworkManager");
    let (s, _) = f.wait("Wi-Fi off", PROMPT, |s| s.wifi.as_ref().is_some_and(|w| !w.enabled));
    assert_eq!(s.tile_subtitle(), "not connected");

    f.set(|w| home(w, DEV_A));
    f.kernel.wifi_up(true);
    f.announce(NM, "org.freedesktop.NetworkManager");
    f.wait("Wi-Fi on and connected again", PROMPT, |s| active_ssid(s) == Some("SVETA") && s.status() == LinkStatus::Connected);
}

#[test]
fn connection_lost_and_regained_never_contradicts() {
    let f = at_home();
    // Lid closing: the kernel has lost the carrier, NetworkManager is deactivating (110)
    // and still names the old access point — the moment the shell froze in before.
    f.kernel.wifi_up(false);
    f.set(|w| {
        w.dev.insert(DEV_A.into(), (110, ac_path(1)));
    });
    f.announce(DEV_A, "org.freedesktop.NetworkManager.Device");
    let (s, _) = f.wait("not connected", PROMPT, |s| s.status() == LinkStatus::Unplugged);
    assert_eq!(s.tile_subtitle(), "not connected");
    assert_eq!(active_ssid(&s), None, "the list may not say connected");

    f.set(|w| home(w, DEV_A));
    f.kernel.wifi_up(true);
    f.announce(DEV_A, "org.freedesktop.NetworkManager.Device");
    f.wait("connected again", PROMPT, |s| active_ssid(s) == Some("SVETA") && s.tile_subtitle().starts_with("SVETA"));
}

#[test]
fn opening_the_list_scans_at_most_every_ten_seconds() {
    let f = at_home();
    f.handle.wifi_scan();
    f.wait("scanning", PROMPT, |s| s.wifi.as_ref().is_some_and(|w| w.scanning));
    // Closing and reopening the list at once: no second RequestScan.
    f.handle.wifi_scan();
    f.handle.refresh();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(f.count("RequestScan"), 1);

    // The scan finishes with a new network in range: the list shows it, the spinner stops.
    f.set(|w| {
        w.aps.insert(ap_path(6), secured(b"neighbour-5G", 77, 5240));
        w.aps_of.get_mut(DEV_A).unwrap().push(ap_path(6));
        w.last_scan = 101;
    });
    f.announce(DEV_A, "org.freedesktop.NetworkManager.Device.Wireless");
    let (s, _) = f.wait("scan result", PROMPT, |s| s.wifi.as_ref().is_some_and(|w| !w.scanning && w.aps.iter().any(|a| a.ssid == "neighbour-5G")));
    assert_eq!(ssids(&s)[..2], ["SVETA", "neighbour-5G"]);
}
