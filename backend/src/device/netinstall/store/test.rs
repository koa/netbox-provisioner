use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("netinstall-store-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn npk(length: usize) -> Arc<[u8]> {
    let mut data = NPK_MAGIC.to_vec();
    data.extend_from_slice(&u32::try_from(length).unwrap().to_le_bytes());
    data.resize(8 + length, 7);
    Arc::from(data)
}

fn version(text: &str) -> Version {
    Version::parse(text).unwrap()
}

/// MikroTik as the test has it: no radio packages for mipsbe, everything else a package.
async fn mikrotik(name: String, asked: &AtomicUsize) -> Result<Option<Arc<[u8]>>, Error> {
    asked.fetch_add(1, Ordering::SeqCst);
    Ok((!name.contains("wifi-qcom") || name.contains("-arm")).then(|| npk(100)))
}

#[tokio::test]
async fn a_release_is_stored_in_full_and_replaces_the_one_before() {
    let dir = dir("full");
    let new = version("7.20.8");
    let release = dir.join("7.20.8");
    std::fs::create_dir_all(&release).unwrap();
    // the archive is there from before: not asked for again (a real one needs real kernels)
    std::fs::write(release.join(archive_name(&new)), b"archive").unwrap();
    std::fs::create_dir_all(dir.join("7.19.6")).unwrap();
    std::fs::create_dir_all(dir.join("lost+found")).unwrap();
    std::fs::write(dir.join("7.19.6").join("x.npk"), b"old").unwrap();
    let asked = AtomicUsize::new(0);
    fill(&dir, &new, |name| mikrotik(name, &asked))
        .await
        .unwrap();
    assert_eq!(asked.load(Ordering::SeqCst), ARCHS.len() * PACKAGES.len());
    assert_eq!(stored_version(&dir), Some(new.clone()));
    assert!(release.join("routeros-7.20.8-smips.npk").exists());
    assert!(release.join("wifi-qcom-7.20.8-arm64.npk").exists());
    assert!(release.join("wifi-qcom-7.20.8-mipsbe.npk.absent").exists());
    assert!(!dir.join("7.19.6").exists());
    assert!(dir.join("lost+found").exists());
    // again: nothing to download
    fill(&dir, &new, |name| mikrotik(name, &asked))
        .await
        .unwrap();
    assert_eq!(asked.load(Ordering::SeqCst), ARCHS.len() * PACKAGES.len());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn what_a_write_cut_short_left_goes() {
    let dir = dir("part");
    let new = version("7.20.8");
    let release = dir.join("7.20.8");
    std::fs::create_dir_all(&release).unwrap();
    std::fs::write(release.join(archive_name(&new)), b"archive").unwrap();
    let cut = release.join("routeros-7.20.8-arm64.npk.part");
    std::fs::write(&cut, b"half").unwrap();
    std::fs::write(dir.join("long-term.part"), b"7.20").unwrap();
    let asked = AtomicUsize::new(0);
    fill(&dir, &new, |name| mikrotik(name, &asked))
        .await
        .unwrap();
    assert!(!cut.exists());
    assert!(!dir.join("long-term.part").exists());
    assert!(release.join("routeros-7.20.8-arm64.npk").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn a_broken_download_keeps_the_release_before() {
    let dir = dir("broken");
    std::fs::create_dir_all(dir.join("7.19.6")).unwrap();
    std::fs::write(dir.join("long-term"), "7.19.6").unwrap();
    let new = version("7.20.8");
    std::fs::create_dir_all(dir.join("7.20.8")).unwrap();
    std::fs::write(dir.join("7.20.8").join(archive_name(&new)), b"archive").unwrap();
    let filled = fill(&dir, &new, |name| async move {
        // cut short on the way
        let mut data = npk(100).to_vec();
        if name.contains("arm64") {
            data.truncate(50);
        }
        Ok(Some(Arc::from(data)))
    })
    .await;
    assert!(filled.is_err());
    assert_eq!(stored_version(&dir), Some(version("7.19.6")));
    assert!(dir.join("7.19.6").exists());
    assert!(
        !dir.join("7.20.8")
            .join("routeros-7.20.8-arm64.npk")
            .exists()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn an_empty_answer_is_a_package_mikrotik_has_not() {
    let dir = dir("empty");
    let new = version("7.24.8");
    let release = dir.join("7.24.8");
    std::fs::create_dir_all(&release).unwrap();
    std::fs::write(release.join(archive_name(&new)), b"archive").unwrap();
    // download.mikrotik.com: 200 without a body for wifi-qcom-ac-7.24.8-arm64.npk
    fill(&dir, &new, |name| async move {
        Ok(Some(
            if name.contains("wifi-qcom-ac") && name.contains("arm64") {
                Arc::from(Vec::new())
            } else {
                npk(100)
            },
        ))
    })
    .await
    .unwrap();
    assert_eq!(stored_version(&dir), Some(new));
    assert!(
        release
            .join("wifi-qcom-ac-7.24.8-arm64.npk.absent")
            .exists()
    );
    assert!(release.join("wifi-qcom-ac-7.24.8-arm.npk").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_package_is_checked_by_its_head() {
    assert!(check("routeros-7.20.8-smips.npk", &npk(10)).is_ok());
    assert!(check("routeros-7.20.8-smips.npk", b"<html>not found</html>").is_err());
    assert!(check("routeros-7.20.8-smips.npk", &npk(10)[..12]).is_err());
}
