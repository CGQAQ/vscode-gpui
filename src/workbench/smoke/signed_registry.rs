//! Answers of a registry that signs its packages, for workflows. Nothing
//! goes to the network.
use super::*;
use ring::signature::Ed25519KeyPair;
use sha2::{Digest, Sha256};

// The key that belongs to the seed [7; 32].
const PEM: &str = "-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEA6kpsY+KcUgq+9VB7Ey7F+ZVHdq6+vnuSQh7qaRRG0iw=\n-----END PUBLIC KEY-----\n";

pub(in crate::workbench) struct Release {
    pub version: &'static str,
    pub preview: bool,
    pub signed: bool,
    pub date: String,
}

impl Release {
    pub fn old(version: &'static str) -> Self {
        Self {
            version,
            preview: false,
            signed: true,
            date: "2020-01-01T00:00:00Z".to_owned(),
        }
    }

    fn entry(&self, publisher: &str, name: &str) -> Value {
        let version = self.version;
        let file = |kind: &str| {
            format!("https://open-vsx.org/api/file/{publisher}/{name}/{version}/{kind}")
        };
        let mut files = json!({"download":file("vsix"), "sha256":file("sha256")});
        if self.signed {
            files["signature"] = json!(file("signature"));
            files["publicKey"] = json!("https://open-vsx.org/api/-/public-key/test");
        }
        json!({
            "namespace":publisher, "name":name, "version":version, "preRelease":self.preview,
            "timestamp":self.date, "engines":{"vscode":"*"}, "targetPlatform":"universal",
            "files":files
        })
    }
}

pub(in crate::workbench) fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in entries {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// The releases and the packages of an extension come from these functions.
pub(in crate::workbench) fn answer(
    url: &url::Url,
    releases: impl Fn(&str, &str) -> Vec<Release>,
    package: impl Fn(&str, &str, &str) -> Vec<u8>,
) -> Vec<u8> {
    let path: Vec<_> = url.path().split('/').collect();
    match path[..] {
        [_, "api", "v2", "-", "query"] => {
            let get = |key: &str| {
                let mut pairs = url.query_pairs();
                pairs.find(|(own, _)| own == key).unwrap().1.into_owned()
            };
            let id = get("extensionId");
            let (publisher, name) = id.split_once('.').unwrap();
            let list: Vec<_> = match get("targetPlatform").as_str() {
                "universal" => (releases(publisher, name).iter())
                    .map(|release| release.entry(publisher, name))
                    .collect(),
                _ => vec![],
            };
            let answer = json!({"offset":0, "totalSize":list.len(), "extensions":list});
            serde_json::to_vec(&answer).unwrap()
        }
        [_, "api", "-", "public-key", "test"] => PEM.into(),
        [_, "api", "file", publisher, name, version, kind] => {
            let data = package(publisher, name, version);
            match kind {
                "sha256" => format!("{:x}", Sha256::digest(&data)).into_bytes(),
                "signature" => {
                    let signer = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
                    archive(&[(".signature.sig", signer.sign(&data).as_ref())])
                }
                _ => data,
            }
        }
        [_, "api", publisher, name, which] => {
            let known = releases(publisher, name);
            let mut found = known.iter();
            let found = found.find(|entry| which == "latest" || entry.version == which);
            serde_json::to_vec(&found.unwrap().entry(publisher, name)).unwrap()
        }
        [_, "api", publisher, name, target, version] => {
            let known = releases(publisher, name);
            let found = known.iter().find(|entry| entry.version == version);
            let mut entry = found.unwrap().entry(publisher, name);
            entry["targetPlatform"] = json!(target);
            serde_json::to_vec(&entry).unwrap()
        }
        _ => panic!("Unexpected registry request {url}"),
    }
}
