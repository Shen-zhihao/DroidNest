use std::fs::File;
use std::io::Read;

use droidnest_runtime::ResourceTable;
use zip::ZipArchive;

#[test]
#[ignore = "requires Airhand 1.0.3 in DROIDNEST_AIRHAND_APK"]
fn parses_real_airhand_resource_table() {
    let path = std::env::var_os("DROIDNEST_AIRHAND_APK").expect("set DROIDNEST_AIRHAND_APK");
    let file = File::open(path).expect("open Airhand APK");
    let mut archive = ZipArchive::new(file).expect("open APK zip");
    let mut entry = archive.by_name("resources.arsc").expect("resources.arsc");
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).expect("read resources.arsc");

    let table = ResourceTable::parse(&bytes).expect("parse resources.arsc");

    assert!(table.string_count() > 0);
}

#[test]
fn rejects_truncated_resource_table() {
    assert!(ResourceTable::parse(&[0x02, 0x00, 0x0c, 0x00]).is_err());
}
