use std::collections::BTreeSet;

const SCRIPT: &str = include_str!("../../../installer.iss");

#[test]
fn artwork_matches_the_scaling_and_theme_defaults() {
    // Inno scales the full and small wizard artwork to 534x1022 and 159x159 at 250% DPI.
    for (directive, name, data, aspect, minimum) in [
        (
            "WizardImageFile",
            "wizard.png",
            include_bytes!("../../../wizard.png").as_slice(),
            (164, 314),
            534,
        ),
        (
            "WizardSmallImageFile",
            "mark.png",
            include_bytes!("../../../mark.png").as_slice(),
            (1, 1),
            159,
        ),
    ] {
        for suffix in ["", "DynamicDark"] {
            let expected = format!("{directive}{suffix}={name}");
            assert!(SCRIPT.lines().any(|line| line == expected), "{expected}");
        }
        assert!(data.starts_with(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"));
        let width = u64::from(u32::from_be_bytes(data[16..20].try_into().unwrap()));
        let height = u64::from(u32::from_be_bytes(data[20..24].try_into().unwrap()));
        assert_eq!(width * aspect.1, height * aspect.0, "{name}");
        assert!(width >= minimum, "{name}");
    }
}

#[test]
fn setup_launcher_and_removal_share_the_same_windows_icon() {
    assert!(SCRIPT.lines().any(|line| line == "SetupIconFile=icon.ico"));
    assert!(include_str!("../../../uninstall.rc").contains("ICON \"icon.ico\""));
    let icon = include_bytes!("../../../icon.ico");
    assert_eq!(
        icon,
        include_bytes!("../../../../../apps/laptop/src-tauri/icons/icon.ico")
    );
    assert_eq!(icon[0..4], [0, 0, 1, 0]);
    let count = usize::from(u16::from_le_bytes(icon[4..6].try_into().unwrap()));
    let table_end = 6 + 16 * count;
    let mut sizes = BTreeSet::new();
    for row in icon[6..table_end].as_chunks::<16>().0 {
        let width = row[0];
        assert_eq!(width, row[1]);
        assert_eq!(u16::from_le_bytes(row[6..8].try_into().unwrap()), 32);
        let length = usize::try_from(u32::from_le_bytes(row[8..12].try_into().unwrap())).unwrap();
        let offset = usize::try_from(u32::from_le_bytes(row[12..16].try_into().unwrap())).unwrap();
        assert!(length > 0 && offset >= table_end && offset + length <= icon.len());
        sizes.insert(if width == 0 { 256 } else { u16::from(width) });
    }
    assert!(BTreeSet::from([16, 32, 48, 64, 256]).is_subset(&sizes));
}

#[test]
fn window_titles_and_confirmation_prompts_cover_both_roles() {
    assert!(SCRIPT.lines().any(|line| line == "DisableWelcomePage=no"));
    let (_, messages) = SCRIPT.split_once("[Messages]").unwrap();
    let (messages, _) = messages.split_once("[Files]").unwrap();
    for (title, keys) in [
        (
            "Stream-IO Installer",
            ["SetupAppTitle", "SetupWindowTitle", "ExitSetupTitle"].as_slice(),
        ),
        (
            "Stream-IO Uninstaller",
            ["UninstallAppTitle", "UninstallAppFullTitle"].as_slice(),
        ),
    ] {
        for key in keys {
            let expected = format!("{key}={title}");
            assert!(messages.lines().any(|line| line == expected), "{expected}");
        }
    }
    assert!(
        messages
            .lines()
            .any(|line| line.starts_with("ExitSetupMessage=") && line.contains("{#KitRole}"))
    );
    let prompts: Vec<_> = messages
        .lines()
        .filter(|line| line.starts_with("ConfirmUninstall="))
        .collect();
    assert_eq!(prompts.len(), 1);
    for fragment in [
        "%1",
        "credentials and approvals will stay",
        "revoke pairing on both PCs",
    ] {
        assert!(prompts[0].contains(fragment), "{fragment}");
    }
}

#[test]
fn windows_controls_keep_keyboard_navigation_and_contrast_defaults() {
    let lines: Vec<_> = SCRIPT.lines().collect();
    let start = lines
        .iter()
        .position(|line| *line == "#if VER >= EncodeVer(6, 6, 0)")
        .unwrap();
    let dynamic = &lines[start + 1..];
    let end = dynamic.iter().position(|line| *line == "#endif").unwrap();
    assert_eq!(
        dynamic[0],
        "WizardStyle=modern dynamic polar excludelightbuttons"
    );
    assert_eq!(dynamic[end - 2..end], ["#else", "WizardStyle=modern"]);
    for expected in [
        "DialogFontName=Segoe UI",
        "WelcomeFontName=Segoe UI",
        "WelcomeLabel1=Install Stream I/O {#KitRole}",
        "WizardReady=Install {#KitRole} for this account?",
        "InfoBeforeFile=Start-Here.txt",
    ] {
        assert!(lines.contains(&expected), "{expected}");
    }
    for (key, _) in lines.iter().filter_map(|line| line.split_once('=')) {
        let key = key.to_ascii_lowercase();
        let custom_button = key.strip_prefix("button").is_some_and(|suffix| {
            !suffix.is_empty()
                && suffix
                    .chars()
                    .all(|character| character.is_alphanumeric() || character == '_')
        });
        assert!(
            !custom_button && key != "wizardsizepercent" && key != "wizardresizable",
            "{key}"
        );
    }
}
