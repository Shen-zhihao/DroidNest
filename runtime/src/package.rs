use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageKind {
    Apk,
    Apks,
    Apkm,
    Xapk,
}

impl PackageKind {
    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "apk" => Some(Self::Apk),
            "apks" => Some(Self::Apks),
            "apkm" => Some(Self::Apkm),
            "xapk" => Some(Self::Xapk),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PackageKind;
    use std::path::Path;

    #[test]
    fn recognizes_supported_package_extensions() {
        assert_eq!(
            PackageKind::from_path(Path::new("demo.apk")),
            Some(PackageKind::Apk)
        );
        assert_eq!(
            PackageKind::from_path(Path::new("demo.APKM")),
            Some(PackageKind::Apkm)
        );
        assert_eq!(PackageKind::from_path(Path::new("demo.zip")), None);
    }
}
