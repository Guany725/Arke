use super::*;

/// 0.10's enum: three variants, same rename rule. It must read what this version saves.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Material010 {
    Mica,
    MicaAlt,
    Solid,
}

/// The part of 0.10's settings that a file it can't read would fail on. Like 0.10's, it
/// ignores keys it doesn't know, such as `version` and the keys kept unread.
#[derive(Deserialize)]
struct Look010 {
    material: Material010,
}

/// The language setting is written as it was when the languages were enum variants, for
/// every language of the list, and each name reads back as the same language; a name the
/// version doesn't know is an error, which the lenient read turns into the default.
#[test]
fn the_language_setting_keeps_its_names() {
    let json = |language: Language| serde_json::to_value(language).unwrap();
    assert_eq!(json(Language::System), "system");
    for (code, name) in [
        ("zh-TW", "zh_tw"),
        ("zh-CN", "zh_cn"),
        ("en", "en"),
        ("ja", "ja"),
        ("de", "de"),
        ("es", "es"),
        ("pt-BR", "pt_br"),
        ("ru", "ru"),
        ("fr", "fr"),
        ("ko", "ko"),
        ("th", "th"),
    ] {
        let language = Language::of(code).unwrap();
        assert_eq!(json(language), name, "{code}");
        assert_eq!(
            serde_json::from_value::<Language>(json(language)).unwrap(),
            language
        );
    }
    for lang in arke_lang::LANGS {
        let language = Language::Is(lang);
        let back = serde_json::from_value::<Language>(json(language)).unwrap();
        assert_eq!(back, language, "{}", lang.code);
    }
    assert!(serde_json::from_value::<Language>(serde_json::json!("klingon")).is_err());
}

/// Global search network locations: user-added plus, when auto is on, network drives and recent shares,
/// minus exclusions, without duplicates.
#[test]
fn searched_network_merges_auto_and_exclusions() {
    let p = PathBuf::from;
    let mut s = Settings {
        search_network: vec![p(r"\\nas\manual")],
        net_places: vec![p(r"\\nas\recent"), p(r"\\nas\manual")],
        search_network_excluded: vec![p(r"\\nas\recent")],
        ..Settings::default()
    };
    assert_eq!(
        s.searched_network(&[p(r"X:\"), p(r"Y:\")], |_| None),
        [p(r"\\nas\manual"), p(r"X:\"), p(r"Y:\")]
    );
    s.search_network_auto = false;
    assert_eq!(
        s.searched_network(&[p(r"X:\")], |_| None),
        [p(r"\\nas\manual")]
    );
}

/// Auto mode leaves WebDAV locations out (mapped drives and recent shares alike), while one the
/// user added by hand is indexed as before (#1592).
#[test]
fn auto_mode_skips_webdav_locations() {
    let p = PathBuf::from;
    let dav_drive = p(r"W:\");
    let unc = |path: &Path| {
        (path == Path::new(r"W:\")).then(|| p(r"\\corp.sharepoint.com@SSL\DavWWWRoot\docs"))
    };
    let s = Settings {
        search_network: vec![p(r"\\h@SSL\DavWWWRoot\mine")],
        net_places: vec![p(r"\\nas\recent"), p(r"\\h@SSL\DavWWWRoot\recent")],
        ..Settings::default()
    };
    let drives = [p(r"X:\"), dav_drive.clone()];
    assert_eq!(
        s.searched_network(&drives, unc),
        [p(r"\\h@SSL\DavWWWRoot\mine"), p(r"X:\"), p(r"\\nas\recent")]
    );
    assert!(!s.auto_covers(&dav_drive, &drives, unc));
    assert!(s.auto_covers(Path::new(r"X:\"), &drives, unc));
    assert!(!s.auto_covers(Path::new(r"\\h@SSL\DavWWWRoot\recent"), &drives, unc));
}

/// A UTF-8 BOM from Notepad or PowerShell still loads instead of falling back to defaults,
/// which would overwrite the settings on the next save.
#[test]
fn settings_with_a_byte_order_mark_still_load() {
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(br#"{"global_search": true, "show_hidden": true}"#);
    let s = parse_settings(&bytes, Path::new("settings.json")).unwrap();
    assert!(s.global_search && s.show_hidden);
}

/// #499: "first", as 0.10 saved it, now means "before files" (File Explorer); "always_first" is
/// the new choice, and each gives its own sort spec.
#[test]
fn folder_order_is_read_and_reaches_the_sort_spec() {
    let path = Path::new("settings.json");
    let load = |json: &[u8]| parse_settings(json, path).unwrap();
    let before = load(br#"{"folders": "first"}"#);
    assert_eq!(before.folders, FolderOrder::First);
    let spec = before.default_sort();
    assert!(!spec.mixed && !spec.always_first);
    assert!(
        !SortSpec {
            ascending: false,
            ..spec
        }
        .folders_lead()
    );
    let always = load(br#"{"folders": "always_first"}"#);
    assert_eq!(always.folders, FolderOrder::AlwaysFirst);
    let spec = always.default_sort();
    assert!(!spec.mixed && spec.always_first);
    assert!(
        SortSpec {
            ascending: false,
            ..spec
        }
        .folders_lead()
    );
    let mixed = load(br#"{"folders": "mixed"}"#);
    assert!(mixed.default_sort().mixed);
    assert_eq!(
        load(b"{}").folders,
        FolderOrder::First,
        "File Explorer's by default"
    );
}

/// Changed shortcuts are written to the file and read back; files from before have none.
#[test]
fn changed_shortcuts_survive_a_save() {
    let mut s = Settings::default();
    s.shortcuts
        .insert("go_up".to_owned(), vec!["ctrl-alt-u".to_owned()]);
    s.shortcuts.insert("refresh".to_owned(), Vec::new());
    s.recent_commands = vec!["refresh".to_owned()];
    let bytes = serde_json::to_vec(&s).unwrap();
    let back = parse_settings(&bytes, Path::new("settings.json")).unwrap();
    assert_eq!(back.shortcuts, s.shortcuts);
    assert_eq!(back.recent_commands, s.recent_commands);
    let old = parse_settings(br#"{"show_hidden": true}"#, Path::new("settings.json")).unwrap();
    assert!(old.shortcuts.is_empty() && old.recent_commands.is_empty());
}

/// #604: a command cleared in Settings is stored as an empty list of keys and stays cleared
/// after a save.
#[test]
fn a_cleared_shortcut_is_stored_as_an_empty_list() {
    let mut s = Settings::default();
    crate::commands::clear(&mut s.shortcuts, "refresh");
    assert_eq!(s.shortcuts.get("refresh"), Some(&Vec::new()));
    let bytes = serde_json::to_vec(&s).unwrap();
    let back = parse_settings(&bytes, Path::new("settings.json")).unwrap();
    assert_eq!(back.shortcuts, s.shortcuts);
    let refresh = crate::commands::find("refresh").unwrap();
    assert!(crate::commands::keys_of(refresh, &back.shortcuts).is_empty());
    crate::commands::clear(&mut s.shortcuts, "no_such_command");
    assert_eq!(s.shortcuts.len(), 1);
}

/// #278: pinned commands learned to have no source of their own before 0.8.0-rc.2 (a file
/// without `menu_pin_seen`) are learned again; once it is written by this version, they keep it.
#[test]
fn ownerless_pins_are_learned_again_once() {
    let path = Path::new("settings.json");
    let old = parse_settings(
        br#"{"menu_pin_owners": {"Tools / 01_one": "-", "Edit": "verb:Edit"}}"#,
        path,
    )
    .unwrap();
    assert_eq!(old.menu_pin_owners["Tools / 01_one"], "", "learned again");
    assert_eq!(old.menu_pin_owners["Edit"], "verb:Edit", "kept");
    let saved = serde_json::to_vec(&old).unwrap();
    let mut back = parse_settings(&saved, path).unwrap();
    back.menu_pin_owners
        .insert("Tools / 01_one".into(), "-".into());
    let again = parse_settings(&serde_json::to_vec(&back).unwrap(), path).unwrap();
    assert_eq!(again.menu_pin_owners["Tools / 01_one"], "-", "only once");
}

/// Each kind of history can be turned off on its own, and all are on until then (#977).
#[test]
fn each_kind_of_history_has_its_own_switch() {
    let old = parse_settings(b"{}", Path::new("settings.json")).unwrap();
    assert!(old.remember_folders && old.remember_commands && old.home_recent_files);
    assert!(old.search_history);
    let mut s = Settings::default();
    s.remember(Path::new(r"C:\a"));
    assert_eq!(s.recent, [PathBuf::from(r"C:\a")]);
    s.remember_folders = false;
    s.remember(Path::new(r"C:\b"));
    s.remember_share(Path::new(r"\\nas\share\x"));
    assert_eq!(s.recent, [PathBuf::from(r"C:\a")], "nothing new while off");
    assert!(s.net_places.is_empty());
    let off = parse_settings(
        br#"{"remember_folders": false, "home_recent_files": false}"#,
        Path::new("settings.json"),
    )
    .unwrap();
    assert!(!off.remember_folders && !off.home_recent_files && off.remember_commands);
}

/// "Copy path" keeps its quotes unless the setting says otherwise (#408 #391).
#[test]
fn copy_path_styles_write_paths_as_named() {
    assert_eq!(CopyPathStyle::Quoted.format(r"C:\a b\c"), r#""C:\a b\c""#);
    assert_eq!(CopyPathStyle::Plain.format(r"C:\a b\c"), r"C:\a b\c");
    assert_eq!(CopyPathStyle::Slash.format(r"C:\a b\c"), "C:/a b/c");
    let old = parse_settings(b"{}", Path::new("settings.json")).unwrap();
    assert_eq!(old.copy_path_style, CopyPathStyle::Quoted);
    let slash = parse_settings(
        br#"{"copy_path_style": "slash"}"#,
        Path::new("settings.json"),
    )
    .unwrap();
    assert_eq!(slash.copy_path_style, CopyPathStyle::Slash);
}

/// Settings from before 0.5 get the new near-black dark theme; the gray one is a choice.
#[test]
fn dark_shade_defaults_to_black() {
    let old = parse_settings(br#"{"theme": "dark"}"#, Path::new("settings.json")).unwrap();
    assert_eq!(old.dark_shade, DarkShade::Black);
    let gray = parse_settings(br#"{"dark_shade": "gray"}"#, Path::new("settings.json")).unwrap();
    assert_eq!(gray.dark_shade, DarkShade::Gray);
}

/// Settings from before 0.7 kept one window's tabs and the last placement: they become the one
/// window of the last session. A file with every window keeps them as they are.
#[test]
fn an_old_single_window_session_becomes_the_first_window() {
    let old = br#"{
            "session": {"tabs": [{"panes": ["C:\\a", "C:\\b"]}, {"panes": ["C:\\c"]}], "active": 1},
            "window": {"x": 10, "y": 20, "width": 900, "height": 700}
        }"#;
    let s = parse_settings(old, Path::new("settings.json")).unwrap();
    let windows = s.last_windows();
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].session, s.session);
    assert_eq!(windows[0].session.active, 1);
    assert_eq!(windows[0].place, s.window);
    assert_eq!(windows[0].first_folder(), Some(&PathBuf::from(r"C:\a")));

    let tab = |path: &str| SessionTab {
        panes: vec![PathBuf::from(path)],
        active_pane: 0,
        ratio: 0.5,
        pinned: false,
        name: None,
        synced: false,
        home: false,
        page: None,
        expanded: Vec::new(),
        other: serde_json::Map::new(),
    };
    let window = |path: &str| SessionWindow {
        session: Session {
            tabs: vec![tab(path)],
            active: 0,
            workspace: None,
            other: serde_json::Map::new(),
        },
        place: None,
        taskbar: None,
    };
    let new = Settings {
        session: window(r"C:\front").session,
        session_windows: vec![window(r"C:\front"), window(r"C:\behind")],
        ..Settings::default()
    };
    let bytes = serde_json::to_vec(&new).unwrap();
    let back = parse_settings(&bytes, Path::new("settings.json")).unwrap();
    assert_eq!(back.session_windows, new.session_windows);
    // Nothing to restore in an empty session.
    assert!(Settings::default().last_windows().is_empty());
}

/// "Open folders from other apps in a tab" turned off before 0.7 keeps single window mode off.
#[test]
fn the_old_tab_switch_carries_over_to_single_window() {
    let off = parse_settings(
        br#"{"open_external_in_tab": false}"#,
        Path::new("settings.json"),
    )
    .unwrap();
    assert!(!off.single_window);
    let default = parse_settings(b"{}", Path::new("settings.json")).unwrap();
    assert!(default.single_window);
    // The old key isn't written back.
    let json = serde_json::to_string(&off).unwrap();
    assert!(!json.contains("open_external_in_tab"), "{json}");
}

/// Before 0.8 only This PC collapsed: a file with `this_pc_collapsed: true` keeps it collapsed,
/// the old key isn't written back, and a section name from a later version is skipped rather
/// than failing the file.
#[test]
fn collapsed_this_pc_carries_over_to_the_sections() {
    let read = |json: &[u8]| parse_settings(json, Path::new("settings.json")).unwrap();
    let old = read(br#"{"this_pc_collapsed": true, "show_hidden": true}"#);
    assert_eq!(old.collapsed_sections, vec![SidebarSection::ThisPc]);
    assert!(old.show_hidden, "the rest of the file too");
    let json = serde_json::to_string(&old).unwrap();
    assert!(!json.contains("this_pc_collapsed"), "{json}");
    assert!(
        json.contains(r#""collapsed_sections":["this_pc"]"#),
        "{json}"
    );

    assert!(
        read(br#"{"this_pc_collapsed": false}"#)
            .collapsed_sections
            .is_empty()
    );
    // The new key wins once it is there.
    let both = read(br#"{"this_pc_collapsed": true, "collapsed_sections": ["network"]}"#);
    assert_eq!(both.collapsed_sections, vec![SidebarSection::Network]);
    // The tabs collapsed for a while during 0.8's development; that's dropped.
    assert!(
        read(br#"{"collapsed_sections": ["tabs"]}"#)
            .collapsed_sections
            .is_empty()
    );
    let later = read(br#"{"collapsed_sections": ["network", "someday", "network"]}"#);
    assert_eq!(later.collapsed_sections, vec![SidebarSection::Network]);

    let mut s = Settings::default();
    s.toggle_collapsed(SidebarSection::Favorites);
    assert!(s.is_collapsed(SidebarSection::Favorites));
    assert!(!s.is_collapsed(SidebarSection::ThisPc));
    s.toggle_collapsed(SidebarSection::Favorites);
    assert!(s.collapsed_sections.is_empty());
}

/// The arranged regions (`layout.rs`): a file from before them loads with the built-in
/// arrangement, one that has them keeps them as written, and a list of another shape (edited
/// by hand, a later version's) is left out alone instead of failing the file.
#[test]
fn the_arranged_regions_load_from_old_and_odd_files() {
    let read = |json: &[u8]| parse_settings(json, Path::new("settings.json")).unwrap();
    let old = read(br#"{"show_hidden": true, "hidden_sections": ["network"]}"#);
    assert!(old.show_hidden);
    assert!(old.sidebar_order.is_empty() && old.pane_bar_order.is_empty());
    assert!(old.pane_bar_hidden.is_empty() && old.nav_hidden.is_empty());
    assert_eq!(old.hidden_sections, vec![SidebarSection::Network]);

    let arranged = read(
        br#"{"sidebar_order": ["tabs", "home", "someday"], "pane_bar_order": ["delete"],
                "pane_bar_hidden": ["cut"], "nav_hidden": ["refresh"]}"#,
    );
    assert_eq!(arranged.sidebar_order, ["tabs", "home", "someday"]);
    assert_eq!(arranged.pane_bar_order, ["delete"]);
    assert_eq!(arranged.pane_bar_hidden, ["cut"]);
    assert_eq!(arranged.nav_hidden, ["refresh"]);
    let json = serde_json::to_string(&arranged).unwrap();
    assert!(json.contains(r#""pane_bar_hidden":["cut"]"#), "{json}");

    let odd = read(
        br#"{"show_hidden": true, "sidebar_order": "tabs", "pane_bar_hidden": ["cut", 3, null]}"#,
    );
    assert!(odd.show_hidden, "the rest of the file loads");
    assert!(odd.sidebar_order.is_empty());
    assert_eq!(odd.pane_bar_hidden, ["cut"]);
}

/// Hidden sidebar sections are kept, once each; a name from a later version is skipped.
#[test]
fn hidden_sections_are_kept() {
    let read = |json: &[u8]| parse_settings(json, Path::new("settings.json")).unwrap();
    assert!(Settings::default().hidden_sections.is_empty());
    let later = read(br#"{"hidden_sections": ["home", "someday", "this_pc", "home", "network"]}"#);
    assert_eq!(
        later.hidden_sections,
        vec![
            SidebarSection::Home,
            SidebarSection::ThisPc,
            SidebarSection::Network
        ]
    );
    let json = serde_json::to_string(&later).unwrap();
    assert!(
        json.contains(r#""hidden_sections":["home","this_pc","network"]"#),
        "{json}"
    );
    // The Shelf (0.11) is kept; the name 0.10 doesn't know is skipped without losing the rest.
    let shelf = read(br#"{"hidden_sections": ["shelf", "someday"]}"#);
    assert_eq!(shelf.hidden_sections, vec![SidebarSection::Shelf]);
    let json = serde_json::to_string(&shelf).unwrap();
    assert!(json.contains(r#""hidden_sections":["shelf"]"#), "{json}");

    let mut s = Settings::default();
    s.set_hidden(SidebarSection::Favorites, true);
    s.set_hidden(SidebarSection::Favorites, true);
    assert_eq!(s.hidden_sections, vec![SidebarSection::Favorites]);
    assert!(s.is_hidden(SidebarSection::Favorites));
    assert!(
        !s.is_collapsed(SidebarSection::Favorites),
        "hidden isn't collapsed"
    );
    s.set_hidden(SidebarSection::Favorites, false);
    assert!(s.hidden_sections.is_empty());
}

/// Each part of Home hides on its own (#1551): a file from before has none hidden and keeps
/// its recent files switch, what is hidden is written back, and the favorites and the
/// network stay hidden where the sidebar hides them.
#[test]
fn home_parts_hide_on_their_own() {
    let read = |json: &[u8]| parse_settings(json, Path::new("settings.json")).unwrap();
    let old = read(br#"{"home_recent_files": false}"#);
    assert!(old.home_hidden.is_empty());
    assert!(
        old.home_own_hidden(HomePart::Recent),
        "the old switch counts"
    );
    assert!(old.home_shows(HomePart::Drives));

    let later = read(br#"{"home_hidden": ["drives", "someday", 3, "network"]}"#);
    assert_eq!(later.home_hidden, ["drives", "someday", "network"]);
    assert!(!later.home_shows(HomePart::Drives));
    assert!(!later.home_shows(HomePart::Network));
    assert!(later.home_shows(HomePart::Favorites));
    let json = serde_json::to_string(&later).unwrap();
    assert!(
        json.contains(r#""home_hidden":["drives","someday","network"]"#),
        "{json}"
    );

    let mut s = Settings::default();
    for part in HomePart::ALL {
        assert!(s.home_shows(part), "{part:?} is shown by default");
    }
    s.set_home_shows(HomePart::Favorites, false);
    s.set_home_shows(HomePart::Favorites, false);
    assert_eq!(s.home_hidden, ["favorites"], "once");
    assert!(
        !s.is_hidden(SidebarSection::Favorites),
        "the sidebar keeps them"
    );
    s.set_home_shows(HomePart::Recent, false);
    assert!(!s.home_recent_files && s.home_hidden == ["favorites"]);
    s.set_home_shows(HomePart::Drives, false);
    s.set_home_shows(HomePart::Network, false);
    assert!(HomePart::ALL.iter().all(|&part| !s.home_shows(part)));
    s.set_home_shows(HomePart::Drives, true);
    assert!(s.home_shows(HomePart::Drives));

    // The sidebar's hiding hides on Home too, and showing it there shows it in both.
    let mut s = Settings::default();
    s.set_hidden(SidebarSection::Network, true);
    assert!(!s.home_shows(HomePart::Network));
    assert!(!s.home_own_hidden(HomePart::Network));
    s.set_home_shows(HomePart::Network, true);
    assert!(s.home_shows(HomePart::Network));
    assert!(!s.is_hidden(SidebarSection::Network));
}

/// Home is off while the sidebar hides it, and once no part is left on it. Turned off, it keeps
/// its parts as they were; turned on with none left, it has all of them.
#[test]
fn home_is_off_when_hidden_or_empty() {
    let mut s = Settings::default();
    assert!(s.home_on() && !s.is_hidden(SidebarSection::Home));
    s.set_home_shows(HomePart::Drives, false);
    s.set_hidden(SidebarSection::Home, true);
    assert!(!s.home_on() && s.is_hidden(SidebarSection::Home));
    s.set_hidden(SidebarSection::Home, false);
    assert!(s.home_on());
    assert_eq!(s.home_hidden, ["drives"], "the parts are as they were");

    for part in HomePart::ALL {
        assert!(s.home_on(), "before {part:?}");
        s.set_home_shows(part, false);
    }
    assert!(!s.home_on() && s.is_hidden(SidebarSection::Home));
    s.set_hidden(SidebarSection::Home, false);
    assert!(HomePart::ALL.iter().all(|&part| s.home_shows(part)));

    // What the sidebar hides stays hidden there.
    s.set_hidden(SidebarSection::Network, true);
    for part in HomePart::ALL {
        s.set_home_shows(part, false);
    }
    s.set_hidden(SidebarSection::Home, false);
    assert!(s.home_on() && s.is_hidden(SidebarSection::Network));
}

/// A file with both the old switch and single window mode (an older Arke ran after 0.7 and
/// kept the key it knew) is read, not replaced by the defaults; the new key wins.
#[test]
fn both_tab_switches_in_one_file_still_read() {
    let both = br#"{"single_window": false, "open_external_in_tab": true, "show_hidden": true}"#;
    let s = parse_settings(both, Path::new("settings.json")).expect("read");
    assert!(!s.single_window);
    assert!(s.show_hidden, "the rest of the file too");
    let both = br#"{"open_external_in_tab": false, "single_window": true}"#;
    assert!(
        parse_settings(both, Path::new("settings.json"))
            .unwrap()
            .single_window
    );
}

/// Writes finishing out of order: a write of an older change that ends after a newer one
/// leaves the newer one in the file.
#[test]
fn an_older_write_never_replaces_a_newer_one() {
    let tmp_dir = tempfile::tempdir().unwrap();
    let dir = tmp_dir.path().to_path_buf();
    let path = dir.join("settings.json");
    let written = parking_lot::Mutex::new(0);
    let with_recent = |p: &str| Settings {
        recent: vec![PathBuf::from(p)],
        ..Settings::default()
    };
    save_change(&path, &with_recent(r"C:\new"), 2, &written);
    save_change(&path, &with_recent(r"C:\old"), 1, &written);
    assert_eq!(load(&path).unwrap().recent, [PathBuf::from(r"C:\new")]);
    // The same change again is no newer either.
    save_change(&path, &with_recent(r"C:\again"), 2, &written);
    assert_eq!(load(&path).unwrap().recent, [PathBuf::from(r"C:\new")]);
    save_change(&path, &with_recent(r"C:\newer"), 3, &written);
    assert_eq!(load(&path).unwrap().recent, [PathBuf::from(r"C:\newer")]);
    assert_eq!(*written.lock(), 3);
}

/// Settings saved before the Recycle Bin moved into the pinned list keep it pinned.
#[test]
fn recycle_bin_is_pinned_unless_unpinned() {
    let old = parse_settings(br#"{"pinned": []}"#, Path::new("settings.json")).unwrap();
    assert!(old.recycle_pinned);
    let unpinned =
        parse_settings(br#"{"recycle_pinned": false}"#, Path::new("settings.json")).unwrap();
    assert!(!unpinned.recycle_pinned);
}

/// #416: the tree doesn't follow the folder on a new install, and a file that stores the
/// switch keeps it, either way.
#[test]
fn sidebar_follow_is_off_unless_the_file_says_otherwise() {
    assert!(!Settings::default().sidebar_follow);
    let read = |json: &[u8]| parse_settings(json, Path::new("settings.json")).unwrap();
    assert!(!read(b"{}").sidebar_follow, "no value stored");
    assert!(read(br#"{"sidebar_follow": true}"#).sidebar_follow);
    assert!(!read(br#"{"sidebar_follow": false}"#).sidebar_follow);
    let on = Settings {
        sidebar_follow: true,
        ..Settings::default()
    };
    let bytes = serde_json::to_vec(&on).unwrap();
    assert!(
        read(&bytes).sidebar_follow,
        "written, so stored from then on"
    );
}

#[test]
fn export_and_import_round_trip() {
    let mut mine = Settings {
        density: Density::Compact,
        show_hidden: true,
        recent: vec![PathBuf::from(r"C:\work")],
        ..Settings::default()
    };
    mine.session.tabs.push(SessionTab {
        panes: vec![PathBuf::from(r"C:\tab")],
        active_pane: 0,
        ratio: 0.5,
        pinned: false,
        name: None,
        synced: false,
        home: false,
        page: None,
        expanded: Vec::new(),
        other: serde_json::Map::new(),
    });
    mine.session_windows.push(SessionWindow {
        session: mine.session.clone(),
        place: None,
        taskbar: None,
    });
    let bytes = export_json(&mine).unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(text.contains(EXPORT_MARK));
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        value["recent"],
        serde_json::json!([]),
        "recent folders are not exported"
    );
    assert_eq!(
        value["session"]["tabs"],
        serde_json::json!([]),
        "tabs are not exported"
    );
    assert_eq!(value["session_windows"], serde_json::json!([]));
    let back = parse_export(&bytes).unwrap();
    assert_eq!(back.density, Density::Compact);
    assert!(back.show_hidden);
    assert!(back.session.tabs.is_empty() && back.recent.is_empty());

    let other = Settings {
        recent: vec![PathBuf::from(r"D:\other")],
        ..Settings::default()
    };
    let applied = other.imported(back);
    assert_eq!(applied.density, Density::Compact);
    assert_eq!(applied.recent, vec![PathBuf::from(r"D:\other")]);

    assert!(matches!(
        parse_export(b"{\"name\": \"package\"}"),
        Err(BackupError::NotArke)
    ));
    assert!(matches!(
        parse_export(b"not json"),
        Err(BackupError::NotJson(_))
    ));
    assert!(matches!(parse_export(b"[1, 2]"), Err(BackupError::NotArke)));
}

/// Pinning fills the tiles first, then the list. Unpinning works from either. Entries can move
/// between the two, but not onto full tiles.
#[test]
fn pin_fills_tiles_then_the_list() {
    use crate::shell::{KnownFolder, Place, PlaceKind};
    let places = vec![
        Place {
            label: "User".into(),
            path: PathBuf::from(r"C:\home"),
            kind: PlaceKind::Folder(KnownFolder::Profile),
        },
        Place {
            label: "Desktop".into(),
            path: PathBuf::from(r"C:\home\Desktop"),
            kind: PlaceKind::Folder(KnownFolder::Desktop),
        },
    ];
    let p = |n: usize| PathBuf::from(format!(r"D:\p{n}"));
    let mut s = Settings::default();
    // Default tiles (Desktop) count as pinned; the profile folder is not a tile.
    assert!(s.is_pinned(Path::new(r"C:\home\Desktop"), &places));
    assert!(!s.is_pinned(Path::new(r"C:\home"), &places));

    for n in 1..FAVORITES_MAX {
        s.pin(&p(n), &places);
    }
    assert_eq!(s.tiles(&places).len(), FAVORITES_MAX);
    assert!(s.pinned.is_empty());
    // Tiles full: further pins go to the list; pinning twice changes nothing.
    s.pin(&p(100), &places);
    s.pin(&p(100), &places);
    s.pin(&p(1), &places);
    assert_eq!(s.pinned, [p(100)]);
    assert_eq!(s.tiles(&places).len(), FAVORITES_MAX);
    assert!(s.is_pinned(&p(100), &places));

    // Tiles full, so a list entry cannot move up.
    assert!(!s.move_to_tiles(&p(100), &places));
    assert_eq!(s.pinned, [p(100)]);
    // Moving a tile down (to the front of the list) frees a slot, then the list entry can move up.
    s.move_to_list(&p(3), &places);
    assert_eq!(s.pinned, [p(3), p(100)]);
    assert!(s.move_to_tiles(&p(100), &places));
    assert_eq!(s.pinned, [p(3)]);
    assert_eq!(s.tiles(&places).last(), Some(&p(100)));

    // Unpinning works for tiles, list entries and defaults.
    s.toggle_pin(&p(3), &places);
    s.toggle_pin(&p(100), &places);
    s.unpin(Path::new(r"C:\home\Desktop"), &places);
    assert!(s.pinned.is_empty());
    assert!(!s.is_pinned(&p(100), &places));
    assert!(!s.is_pinned(Path::new(r"C:\home\Desktop"), &places));
    // Removed from the tiles: p100 and Desktop (p3 was in the list at that point).
    assert_eq!(s.tiles(&places).len(), FAVORITES_MAX - 2);
}

/// "Show all as list" puts the tiles at the top of the list in their order; a pin then joins
/// the list instead of making a tile; picked again, the first of the list go back to the
/// tiles (#924).
#[test]
fn favorites_can_all_be_shown_as_a_list() {
    let p = |n: usize| PathBuf::from(format!(r"D:\p{n}"));
    let mut s = Settings {
        favorites: Some(vec![p(1), p(2)]),
        pinned: vec![p(3)],
        ..Settings::default()
    };
    assert!(!s.favorites_in_list());
    s.set_favorites_in_list(true, &[]);
    assert_eq!(s.pinned, [p(1), p(2), p(3)]);
    assert_eq!(s.favorites, Some(Vec::new()));
    assert!(s.favorites_in_list());
    assert_eq!(s.pin(&p(4), &[]), PinPlace::AsList);
    assert_eq!(s.pinned, [p(1), p(2), p(3), p(4)]);
    s.set_favorites_in_list(false, &[]);
    assert_eq!(s.favorites, Some(vec![p(1), p(2), p(3), p(4)]));
    assert!(s.pinned.is_empty());
    assert!(!s.favorites_in_list());
    // The default tiles are tiles, whatever places they come from.
    let s = Settings {
        pinned: vec![p(1)],
        ..Settings::default()
    };
    assert!(!s.favorites_in_list());
}

/// A file is a favorite of the list (#348): never a tile, whether moved, dragged or the list
/// shown as tiles again; unpinned, it is forgotten as a file too.
#[test]
fn a_favorite_file_stays_in_the_list() {
    let p = |n: &str| PathBuf::from(format!(r"D:\{n}"));
    let mut s = Settings {
        favorites: Some(vec![p("a")]),
        ..Settings::default()
    };
    assert_eq!(s.pin_file(&p("notes.txt")), PinPlace::AsList);
    assert_eq!(s.pin_file(&p("notes.txt")), PinPlace::Already);
    assert_eq!(s.pinned, [p("notes.txt")]);
    assert!(s.is_favorite_file(&p("notes.txt")));
    assert!(!s.move_to_tiles(&p("notes.txt"), &[]));
    s.place_pin(&p("notes.txt"), PinSlot::Tile(0), &[]);
    assert_eq!(
        s.insert_pin(&p("notes.txt"), PinSlot::Tile(0), &[]),
        PinSlot::List(0)
    );
    assert_eq!(s.favorites, Some(vec![p("a")]));
    s.set_favorites_in_list(true, &[]);
    s.set_favorites_in_list(false, &[]);
    assert_eq!(s.favorites, Some(vec![p("a")]));
    assert_eq!(s.pinned, [p("notes.txt")]);
    let removed = s.take_favorite(&p("notes.txt"), &[]).unwrap();
    assert!(s.pinned.is_empty() && s.favorite_files.is_empty());
    s.put_back_favorite(&removed, &[]);
    assert_eq!(s.pinned, [p("notes.txt")]);
    assert!(s.is_favorite_file(&p("notes.txt")), "still a file");
}

/// A place taken off the sidebar on its own is known in any letter case, once, and comes
/// back (#670); the Recycle Bin's section is its pin (#1026).
#[test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn places_and_the_recycle_bin_hide_on_their_own() {
    let mut s = Settings::default();
    s.set_place_hidden(Path::new(r"D:\"), true);
    s.set_place_hidden(Path::new(r"d:\"), true);
    assert_eq!(s.hidden_places, [PathBuf::from(r"d:\")]);
    assert!(s.is_place_hidden(Path::new(r"D:\")));
    s.set_place_hidden(Path::new(r"D:\"), false);
    assert!(s.hidden_places.is_empty());
    s.set_hidden(SidebarSection::RecycleBin, true);
    assert!(!s.recycle_pinned && s.is_hidden(SidebarSection::RecycleBin));
    assert!(s.hidden_sections.is_empty(), "kept as its pin");
    s.set_hidden(SidebarSection::RecycleBin, false);
    assert!(s.recycle_pinned);
}

/// Dragging reorders within an area and moves across areas; onto full tiles a list entry swaps.
#[test]
fn dragging_pins_reorders_and_moves_between_areas() {
    let p = |n: usize| PathBuf::from(format!(r"D:\p{n}"));
    let mut s = Settings {
        favorites: Some(vec![p(0), p(1), p(2)]),
        pinned: vec![p(10), p(11)],
        ..Settings::default()
    };
    // Dragging forward within the tiles lands on that slot.
    s.place_pin(&p(0), PinSlot::Tile(2), &[]);
    assert_eq!(s.favorites, Some(vec![p(1), p(2), p(0)]));
    // List entry onto tiles with room: inserted before that slot.
    s.place_pin(&p(11), PinSlot::Tile(0), &[]);
    assert_eq!(s.favorites, Some(vec![p(11), p(1), p(2), p(0)]));
    assert_eq!(s.pinned, [p(10)]);
    // Tile to the end of the list.
    s.place_pin(&p(1), PinSlot::List(usize::MAX), &[]);
    assert_eq!(s.favorites, Some(vec![p(11), p(2), p(0)]));
    assert_eq!(s.pinned, [p(10), p(1)]);
    // Reorder within the list.
    s.place_pin(&p(1), PinSlot::List(0), &[]);
    assert_eq!(s.pinned, [p(1), p(10)]);
    // Dragging does not add unpinned folders.
    s.place_pin(&p(99), PinSlot::Tile(0), &[]);
    assert!(!s.is_pinned(&p(99), &[]));

    // Tiles full: a list entry dragged onto them swaps with that tile.
    let mut full = Settings {
        favorites: Some((0..FAVORITES_MAX).map(p).collect()),
        pinned: vec![p(50), p(51)],
        ..Settings::default()
    };
    full.place_pin(&p(51), PinSlot::Tile(3), &[]);
    let tiles = full.favorites.clone().unwrap();
    assert_eq!(tiles.len(), FAVORITES_MAX);
    assert_eq!(tiles[3], p(51));
    assert_eq!(full.pinned, [p(50), p(3)]);
}

/// Folders dragged onto the sidebar go in at an insertion point, whether pinned before or not.
#[test]
fn inserting_pins_adds_or_moves_them_to_the_insertion_point() {
    let p = |n: usize| PathBuf::from(format!(r"D:\p{n}"));
    let mut s = Settings {
        favorites: Some(vec![p(0), p(1), p(2)]),
        pinned: vec![p(10)],
        ..Settings::default()
    };
    // A new folder between the first two tiles.
    assert_eq!(s.insert_pin(&p(5), PinSlot::Tile(1), &[]), PinSlot::Tile(1));
    assert_eq!(s.favorites, Some(vec![p(0), p(5), p(1), p(2)]));
    // A tile moved forward: the point is counted with it still there.
    assert_eq!(s.insert_pin(&p(0), PinSlot::Tile(3), &[]), PinSlot::Tile(2));
    assert_eq!(s.favorites, Some(vec![p(5), p(1), p(0), p(2)]));
    // A list entry onto the tiles leaves the list; a tile into the list leaves the tiles.
    s.insert_pin(&p(10), PinSlot::Tile(0), &[]);
    assert_eq!(s.favorites, Some(vec![p(10), p(5), p(1), p(0), p(2)]));
    assert!(s.pinned.is_empty());
    s.insert_pin(&p(1), PinSlot::List(usize::MAX), &[]);
    assert_eq!(s.pinned, [p(1)]);

    // Full tiles: the last other tile makes room, to the top of the list.
    let mut full = Settings {
        favorites: Some((0..FAVORITES_MAX).map(p).collect()),
        pinned: vec![p(50)],
        ..Settings::default()
    };
    full.insert_pin(&p(99), PinSlot::Tile(usize::MAX), &[]);
    let tiles = full.favorites.clone().unwrap();
    assert_eq!(tiles.len(), FAVORITES_MAX);
    assert_eq!(tiles.last(), Some(&p(99)));
    assert_eq!(full.pinned, [p(FAVORITES_MAX - 1), p(50)]);
}

/// Acrylic saves so 0.10 still reads the file: `material` keeps a value 0.10 knows and the
/// backdrop goes in a field 0.10 ignores.
#[test]
fn acrylic_saves_so_0_10_can_read_the_file() {
    let tmp_dir = tempfile::tempdir().unwrap();
    let path = tmp_dir.path().join("settings.json");
    let acrylic = Settings {
        material: Material::Acrylic,
        ..Settings::default()
    };
    save(&path, &acrylic).unwrap();
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(json["material"], "mica");
    assert_eq!(json["backdrop"], "acrylic");
    assert_eq!(load(&path).unwrap().material, Material::Acrylic);
    for material in [
        Material::Mica,
        Material::MicaAlt,
        Material::Acrylic,
        Material::Solid,
    ] {
        let saved = Settings {
            material,
            ..Settings::default()
        };
        save(&path, &saved).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let old: Look010 = serde_json::from_slice(&bytes).unwrap();
        let read_as_expected = match material {
            Material::Mica | Material::Acrylic => matches!(old.material, Material010::Mica),
            Material::MicaAlt => matches!(old.material, Material010::MicaAlt),
            Material::Solid => matches!(old.material, Material010::Solid),
        };
        assert!(read_as_expected, "0.10 reads {material:?}");
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            json.get("backdrop").is_some(),
            material == Material::Acrylic,
            "backdrop only for Acrylic"
        );
        assert_eq!(load(&path).unwrap().material, material);
    }
    // A pre-release that wrote `acrylic` into `material`, and a name nobody knows.
    std::fs::write(&path, br#"{"material":"acrylic"}"#).unwrap();
    assert_eq!(load(&path).unwrap().material, Material::Acrylic);
    std::fs::write(&path, br#"{"material":"glass","tint":"accent"}"#).unwrap();
    let odd = load(&path).unwrap();
    assert_eq!(
        (odd.material, odd.tint),
        (Material::default(), Tint::Accent)
    );
    std::fs::write(&path, br#"{"material":"solid","backdrop":"vibrant"}"#).unwrap();
    assert_eq!(load(&path).unwrap().material, Material::Solid);
}

#[test]
fn round_trips_and_tolerates_missing_fields() {
    let tmp_dir = tempfile::tempdir().unwrap();
    let dir = tmp_dir.path().to_path_buf();
    let path = dir.join("settings.json");
    let mut s = Settings::default();
    s.toggle_pin(Path::new(r"C:\a"), &[]);
    s.remember(Path::new(r"C:\b"));
    s.remember(Path::new(r"C:\c"));
    s.remember(Path::new(r"C:\b"));
    s.density = Density::Compact;
    save(&path, &s).unwrap();
    assert_eq!(load(&path), Some(s.clone()));
    assert_eq!(
        s.recent,
        [PathBuf::from(r"C:\b"), PathBuf::from(r"C:\c")],
        "most recent first, no duplicates"
    );
    // Old settings files with missing fields get defaults.
    std::fs::write(&path, br#"{"pinned":["D:\\x"]}"#).unwrap();
    let old = load(&path).unwrap();
    assert_eq!(old.pinned, [PathBuf::from(r"D:\x")]);
    assert_eq!(old.tab_layout, TabLayout::Vertical);
    assert!(
        old.show_extensions
            && old.show_thumbnails
            && old.keep_running
            && old.fast_recycle
            && old.fast_copy,
        "new switches default to on"
    );
    assert!(
        !old.open_folders_in_arke,
        "taking over Explorer is opt-in, never on by default"
    );
    // `--restore-explorer` flips only that switch in the file.
    std::fs::write(
        &path,
        br#"{"pinned":["D:\\x"],"open_folders_in_arke":true}"#,
    )
    .unwrap();
    assert!(turn_off_takeover(&path));
    let off = load(&path).unwrap();
    assert!(!off.open_folders_in_arke);
    assert_eq!(off.pinned, [PathBuf::from(r"D:\x")], "other settings stay");
    std::fs::write(&path, b"{ broken").unwrap();
    assert!(
        !turn_off_takeover(&path),
        "an unreadable file is left alone"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"{ broken");
    // Accent is a string; unknown values fall back to the default and other settings still load.
    std::fs::write(&path, br##"{"accent":"#0078D4","density":"compact"}"##).unwrap();
    let blue = load(&path).unwrap();
    assert_eq!(blue.accent, Accent::Color(0x0078d4));
    assert_eq!(blue.density, Density::Compact);
    std::fs::write(&path, br#"{"accent":"sparkly","density":"compact"}"#).unwrap();
    let odd = load(&path).unwrap();
    assert_eq!(odd.accent, Accent::Arke);
    assert_eq!(odd.density, Density::Compact);
    let windows = Settings {
        accent: Accent::Windows,
        ..Settings::default()
    };
    save(&path, &windows).unwrap();
    assert_eq!(load(&path).unwrap().accent, Accent::Windows);
    std::fs::write(&path, br#"{"tint":"accent","material":"mica_alt"}"#).unwrap();
    let look = load(&path).unwrap();
    assert_eq!(
        (look.tint, look.material),
        (Tint::Accent, Material::MicaAlt)
    );
    // Acrylic is stored where 0.10 can read it: `mica` plus a `backdrop`.
    std::fs::write(&path, br##"{"tint":"#102030"}"##).unwrap();
    assert_eq!(load(&path).unwrap().tint, Tint::Color(0x10_2030));
    // The file list's color for the frame (#576) is read back as it was chosen.
    std::fs::write(&path, br#"{"tint":"paper"}"#).unwrap();
    assert_eq!(load(&path).unwrap().tint, Tint::Paper);
    // So is the white file list.
    save(
        &path,
        &Settings {
            tint: Tint::White,
            ..Settings::default()
        },
    )
    .unwrap();
    assert_eq!(load(&path).unwrap().tint, Tint::White);
    assert_eq!(Accent::parse_hex("#0af"), Some(0x00aaff));
    assert_eq!(Accent::parse_hex("0078d4"), Some(0x0078d4));
    assert_eq!(Accent::parse_hex("#0078d"), None);
    assert_eq!(Accent::parse_hex("zzzzzz"), None);
    // What a drag does with no key: read back, and a later version's value is the default.
    std::fs::write(&path, br#"{"drag_default":"copy","density":"compact"}"#).unwrap();
    let copies = load(&path).unwrap();
    assert_eq!(
        copies.drag_default,
        crate::explorer::drop_policy::DragDefault::Copy
    );
    std::fs::write(&path, br#"{"drag_default":"ask","density":"compact"}"#).unwrap();
    let later = load(&path).unwrap();
    assert_eq!(
        later.drag_default,
        crate::explorer::drop_policy::DragDefault::Explorer
    );
    assert_eq!(later.density, Density::Compact);
    // A corrupt file does not panic.
    std::fs::write(&path, b"{not json").unwrap();
    assert_eq!(load(&path), None);
}

#[test]
fn plain_http_allowances_are_per_origin_and_persist() {
    let mut s = Settings::default();
    assert!(s.insecure_http.is_empty(), "nothing is allowed by default");
    s.set_insecure_http("http://u@nas", true);
    s.set_insecure_http("http://u@nas", true);
    s.set_insecure_http("http://u@other", true);
    assert_eq!(s.insecure_http, ["http://u@nas", "http://u@other"]);
    let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(back.insecure_http, s.insecure_http);
    s.set_insecure_http("http://u@nas", false);
    assert_eq!(s.insecure_http, ["http://u@other"]);
}

/// The other servers a location may be sent on to (#381) are per location, kept once each,
/// and persist.
#[test]
fn redirect_allowances_are_per_location_and_persist() {
    let mut s = Settings::default();
    assert!(s.dav_redirects.is_empty(), "nothing is allowed by default");
    let cdn = "https://cdn.example.net:443";
    s.set_dav_redirect("https://u@nas:443", cdn, true);
    s.set_dav_redirect("https://u@nas:443", cdn, true);
    s.set_dav_redirect("https://u@other:443", cdn, true);
    assert_eq!(s.dav_redirects["https://u@nas:443"], [cdn]);
    let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(back.dav_redirects, s.dav_redirects);
    s.set_dav_redirect("https://u@nas:443", cdn, false);
    assert!(!s.dav_redirects.contains_key("https://u@nas:443"));
    assert_eq!(s.dav_redirects.len(), 1);
}

/// #528: the status chip is on by default, also in a settings file from before it, and
/// turned off it stays off.
#[test]
fn the_status_chip_is_on_unless_turned_off() {
    assert!(Settings::default().status_chip);
    let old: Settings = serde_json::from_str(r#"{"show_checkboxes": true}"#).unwrap();
    assert!(old.status_chip && old.show_checkboxes);
    let off = Settings {
        status_chip: false,
        ..Settings::default()
    };
    let back: Settings = serde_json::from_str(&serde_json::to_string(&off).unwrap()).unwrap();
    assert!(!back.status_chip);
}

#[test]
fn saved_remote_places_replace_by_url_and_hold_no_password() {
    let mut s = Settings::default();
    let place = |url: &str, key: Option<&str>| RemotePlace {
        url: PathBuf::from(url),
        key_file: key.map(PathBuf::from),
        other: serde_json::Map::new(),
    };
    s.save_remote_place(place("sftp://a@nas", None));
    s.save_remote_place(place("https://dav.example.com/files", None));
    s.save_remote_place(place("sftp://a@nas", Some(r"C:\k\id_ed25519")));
    assert_eq!(s.remote_places.len(), 2, "same URL replaces");
    assert_eq!(
        s.remote_places[0],
        place("sftp://a@nas", Some(r"C:\k\id_ed25519"))
    );
    let json = serde_json::to_string(&s).unwrap();
    assert!(json.contains("remote_places") && !json.contains("password"));
    let back: Settings = serde_json::from_str(&json).unwrap();
    assert_eq!(back.remote_places, s.remote_places);
    s.forget_remote_place(Path::new("sftp://a@nas"));
    assert_eq!(
        s.remote_places,
        [place("https://dav.example.com/files", None)]
    );
}

#[test]
#[cfg_attr(not(windows), ignore = "UNC paths")]
fn a_removed_share_is_not_remembered_again() {
    let mut s = Settings::default();
    s.remember_share(Path::new(r"\\nas\docs\a"));
    s.forget_share(Path::new(r"\\nas\docs"));
    assert!(s.net_places.is_empty());
    s.remember_share(Path::new(r"\\NAS\Docs\b"));
    assert!(
        s.net_places.is_empty(),
        "visiting it does not bring it back"
    );
    s.forget_share(Path::new(r"\\nas\docs\"));
    assert_eq!(
        s.net_places_removed.len(),
        1,
        "removed once, whatever the spelling"
    );
}

#[test]
#[cfg_attr(not(windows), ignore = "UNC paths")]
fn saved_copies_of_a_share_are_merged_on_load() {
    let json = r#"{"net_places": ["\\\\nas\\docs", "\\\\NAS\\Docs\\", "\\\\nas\\gone", "\\\\nas\\media"],
            "net_places_removed": ["\\\\NAS\\GONE"]}"#;
    let s = decode(json.as_bytes()).expect("settings decode");
    assert_eq!(
        s.net_places,
        [PathBuf::from(r"\\nas\docs"), PathBuf::from(r"\\nas\media")]
    );
}

#[test]
#[cfg_attr(not(windows), ignore = "UNC paths")]
fn remembers_the_shares_of_network_folders() {
    let mut s = Settings::default();
    s.remember_share(Path::new(r"C:\Users"));
    s.remember_share(Path::new(r"\\?\C:\x"));
    s.remember_share(Path::new(r"\\wsl.localhost\Ubuntu\home"));
    s.remember_share(Path::new(r"\\wsl$\Ubuntu"));
    assert!(
        s.net_places.is_empty(),
        "local and WSL paths are not remembered"
    );
    s.remember_share(Path::new(r"\\nas\docs\2026\report"));
    s.remember_share(Path::new(r"\\nas\media"));
    s.remember_share(Path::new(r"\\NAS\DOCS\other"));
    assert_eq!(
        s.net_places,
        [PathBuf::from(r"\\NAS\DOCS"), PathBuf::from(r"\\nas\media")],
        "the share itself, case-insensitive, newest first"
    );
    for i in 0..10 {
        s.remember_share(Path::new(&format!(r"\\server{i}\share")));
    }
    assert_eq!(s.net_places.len(), NET_PLACES_MAX);
    assert!(s.net_places.contains(&PathBuf::from(r"\\server9\share")));
    s.forget_share(Path::new(r"\\server9\share"));
    assert!(!s.net_places.contains(&PathBuf::from(r"\\server9\share")));
}

#[test]
fn the_win_e_switch_is_read_without_loading_the_rest() {
    assert!(switch(
        br#"{"win_e_opens_arke":true,"pinned":[]}"#,
        "win_e_opens_arke"
    ));
    assert!(switch(
        b"\xEF\xBB\xBF{\"win_e_opens_arke\":true}",
        "win_e_opens_arke"
    ));
    assert!(!switch(
        br#"{"win_e_opens_arke":false}"#,
        "win_e_opens_arke"
    ));
    assert!(
        !switch(br#"{"open_folders_in_arke":true}"#, "win_e_opens_arke"),
        "off unless set"
    );
    assert!(!switch(b"{ broken", "win_e_opens_arke"));
}

#[test]
fn the_redirection_guard_policy_is_off_by_default_and_per_machine() {
    let key = "redirection_guard_by_policy";
    assert!(!Settings::default().redirection_guard_by_policy);
    let old = parse_settings(br#"{"pinned":[]}"#, Path::new("settings.json")).unwrap();
    assert!(!old.redirection_guard_by_policy, "missing in older files");
    let on = Settings {
        redirection_guard_by_policy: true,
        ..Settings::default()
    };
    let json = serde_json::to_vec(&on).unwrap();
    assert!(switch(&json, key), "read early without loading the rest");
    assert!(!switch(br#"{"pinned":[]}"#, key));
    let back: Settings = serde_json::from_slice(&json).unwrap();
    assert!(back.redirection_guard_by_policy);
    // A policy of this PC: not exported, and an import keeps this PC's.
    let exported = export_json(&on).unwrap();
    assert!(!parse_export(&exported).unwrap().redirection_guard_by_policy);
    assert!(on.imported(Settings::default()).redirection_guard_by_policy);
    assert!(!Settings::default().imported(on).redirection_guard_by_policy);
}

#[test]
fn uninstall_keeps_settings_but_turns_takeover_off() {
    let tmp_dir = tempfile::tempdir().unwrap();
    let dir = tmp_dir.path().to_path_buf();
    let path = dir.join("settings.json");
    assert!(turn_off_takeover(&path), "no file, nothing to do");
    let settings = Settings {
        open_folders_in_arke: true,
        show_hidden: true,
        ..Settings::default()
    };
    save(&path, &settings).unwrap();
    assert!(turn_off_takeover(&path));
    let kept = load(&path).unwrap();
    assert!(!kept.open_folders_in_arke);
    assert!(kept.show_hidden, "other settings stay");
}

/// A file from a later version: unknown enum values (also nested, and a value of another
/// shape), unknown top-level keys (one holding nested objects), unknown keys inside known
/// structs (kept in their objects) and a higher version.
const FUTURE: &str = r##"{
        "version": 99,
        "material": "glass",
        "theme": "sepia",
        "update_channel_choice": "beta",
        "tint": {"gradient": ["#102030", "#405060"]},
        "density": "compact",
        "show_hidden": true,
        "accent": "#0078d4",
        "pinned": ["D:\\work"],
        "hidden_sections": ["shelf", "someday"],
        "column_widths": {"name": 300, "rating": 80},
        "session_windows": [
            {"tabs": [{"panes": ["C:\\a"], "page": "downloads", "color": "red"}], "active": 0, "place": null}
        ],
        "future_switch": true,
        "future_look": {"glow": {"strength": 3, "colors": ["#fff", "#000"]}}
    }"##;

/// The keys of [`FUTURE`] this version doesn't know, kept as they were.
fn future_keys() -> serde_json::Map<String, serde_json::Value> {
    object(serde_json::json!({
        "future_switch": true,
        "future_look": {"glow": {"strength": 3, "colors": ["#fff", "#000"]}}
    }))
}

/// The map of a JSON object, as a struct's kept keys hold it.
fn object(value: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    serde_json::from_value(value).unwrap()
}

/// A later version's file loads with every setting this version knows, falls back to the
/// default only for the values it doesn't know, and saves back with its unknown keys and its
/// version, in a file 0.10 still reads.
#[test]
fn a_later_versions_file_loads_and_keeps_what_this_version_does_not_know() {
    let tmp_dir = tempfile::tempdir().unwrap();
    let path = tmp_dir.path().join("settings.json");
    std::fs::write(&path, FUTURE).unwrap();
    let loaded = load(&path).expect("a later version's file loads");
    let expected = Settings {
        version: 99,
        density: Density::Compact,
        show_hidden: true,
        accent: Accent::Color(0x0078d4),
        pinned: vec![PathBuf::from(r"D:\work")],
        hidden_sections: vec![SidebarSection::Shelf],
        column_widths: ColumnWidths {
            name: Some(300),
            other: object(serde_json::json!({"rating": 80})),
            ..ColumnWidths::default()
        },
        session_windows: vec![SessionWindow {
            session: Session {
                tabs: vec![SessionTab {
                    panes: vec![PathBuf::from(r"C:\a")],
                    active_pane: 0,
                    ratio: 0.5,
                    pinned: false,
                    name: None,
                    synced: false,
                    home: false,
                    page: None,
                    expanded: Vec::new(),
                    other: object(serde_json::json!({"color": "red"})),
                }],
                active: 0,
                workspace: None,
                other: serde_json::Map::new(),
            },
            place: None,
            taskbar: None,
        }],
        // `material`, `theme`, `update_channel_choice` and `tint`: their defaults.
        other: future_keys(),
        ..Settings::default()
    };
    assert_eq!(loaded, expected);

    save(&path, &loaded).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(saved["version"], 99, "a later version's number is kept");
    assert_eq!(saved["future_switch"], true);
    assert_eq!(saved["future_look"], future_keys()["future_look"]);
    assert_eq!(saved["column_widths"]["rating"], 80);
    assert_eq!(saved["session_windows"][0]["tabs"][0]["color"], "red");
    assert_eq!(saved["show_hidden"], true);
    assert_eq!(saved["density"], "compact");
    assert_eq!(saved["material"], "mica");
    assert!(saved.get("backdrop").is_none());
    assert!(
        serde_json::from_slice::<Look010>(&bytes).is_ok(),
        "0.10 reads it"
    );
    assert_eq!(load(&path), Some(loaded), "and it reads back the same");
}

/// A later version's keys inside each nested object of the file: a session tab, the session
/// and its saved workspace, a session window and its place, the window place, the Properties
/// window's place, a remote place, the column widths, the column view widths and a drive's
/// table time.
const FUTURE_NESTED: &str = r#"{
        "show_hidden": true,
        "session": {
            "tabs": [{"panes": ["C:\\a"], "tab_color": "red"}],
            "active": 0,
            "workspace": {"name": "Work", "tabs": [0], "workspace_icon": "star"},
            "session_mark": 1
        },
        "session_windows": [
            {
                "tabs": [{"panes": ["C:\\b"], "tab_color": "blue"}],
                "active": 0,
                "place": {"x": 10, "y": 20, "width": 900, "height": 700, "monitor": "DISPLAY2"},
                "window_mark": {"a": [1, 2]}
            }
        ],
        "window": {"x": 10, "y": 20, "width": 900, "height": 700, "snapped": "left"},
        "properties_window": {"x": 5, "y": 6, "width": 500, "pane": "details"},
        "remote_places": [{"url": "sftp://a@nas", "port_knock": [1, 2, 3]}],
        "column_widths": {"name": 300, "rating": 80},
        "column_view_widths": {"parent": 200, "preview": 400},
        "mft_list": {"C:\\": {"ms": 900, "done": true, "method": "usn"}}
    }"#;

/// Where each of [`FUTURE_NESTED`]'s unknown keys is (a JSON pointer).
const FUTURE_NESTED_KEYS: [&str; 12] = [
    "/session/tabs/0/tab_color",
    "/session/workspace/workspace_icon",
    "/session/session_mark",
    "/session_windows/0/tabs/0/tab_color",
    "/session_windows/0/window_mark",
    "/session_windows/0/place/monitor",
    "/window/snapped",
    "/properties_window/pane",
    "/remote_places/0/port_knock",
    "/column_widths/rating",
    "/column_view_widths/preview",
    "/mft_list/C:\\/method",
];

/// A later version's keys inside nested objects load into the object they were in and are
/// written back there when an unrelated setting changes: going back to an older version (a
/// nightly or rc to stable) and forward again loses nothing.
#[test]
fn a_later_versions_keys_inside_nested_settings_are_kept() {
    let tmp_dir = tempfile::tempdir().unwrap();
    let path = tmp_dir.path().join("settings.json");
    std::fs::write(&path, FUTURE_NESTED).unwrap();
    let mut loaded = load(&path).expect("a later version's file loads");
    let keys =
        |map: &serde_json::Map<String, serde_json::Value>| map.keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&loaded.session.tabs[0].other), ["tab_color"]);
    assert_eq!(keys(&loaded.session.other), ["session_mark"]);
    let workspace = loaded.session.workspace.as_ref().unwrap();
    assert_eq!(keys(&workspace.other), ["workspace_icon"]);
    let window = &loaded.session_windows[0];
    assert_eq!(keys(&window.session.tabs[0].other), ["tab_color"]);
    assert_eq!(
        keys(&window.session.other),
        ["window_mark"],
        "the window's own unknown keys, not its place"
    );
    assert_eq!(keys(&window.place.as_ref().unwrap().other), ["monitor"]);
    assert_eq!(keys(&loaded.window.as_ref().unwrap().other), ["snapped"]);
    assert_eq!(
        keys(&loaded.properties_window.as_ref().unwrap().other),
        ["pane"]
    );
    assert_eq!(keys(&loaded.remote_places[0].other), ["port_knock"]);
    assert_eq!(keys(&loaded.column_widths.other), ["rating"]);
    assert_eq!(loaded.column_widths.name, Some(300));
    assert_eq!(keys(&loaded.column_view_widths.other), ["preview"]);
    assert_eq!(keys(&loaded.mft_list[r"C:\"].other), ["method"]);
    assert!(loaded.other.is_empty(), "none of them at the top level");

    // An unrelated change is saved.
    loaded.show_hidden = false;
    save(&path, &loaded).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let future: serde_json::Value = serde_json::from_str(FUTURE_NESTED).unwrap();
    for pointer in FUTURE_NESTED_KEYS {
        assert!(saved.pointer(pointer).is_some(), "{pointer} is lost");
        assert_eq!(saved.pointer(pointer), future.pointer(pointer), "{pointer}");
    }
    assert_eq!(saved["show_hidden"], false);
    assert!(
        serde_json::from_slice::<Look010>(&bytes).is_ok(),
        "0.10 reads it"
    );
    assert_eq!(load(&path), Some(loaded), "and it reads back the same");
}

/// A file of this version with nothing unknown in it saves byte for byte as it was, and its
/// nested objects hold their fields and nothing more: an empty map of kept keys writes
/// nothing.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one value in every nested object, then each object checked"
)]
fn a_current_file_saves_byte_for_byte_as_it_was() {
    let place = WindowPlace {
        x: 10.,
        y: 20.,
        width: 1200.,
        height: 800.,
        maximized: true,
        other: serde_json::Map::new(),
    };
    let session = Session {
        tabs: vec![SessionTab {
            panes: vec![PathBuf::from(r"D:\projects"), PathBuf::from(r"D:\notes")],
            active_pane: 1,
            ratio: 0.4,
            pinned: true,
            name: Some("Projects".to_owned()),
            synced: true,
            home: false,
            page: Some(SessionPage::Recycle),
            expanded: vec![vec!["src".to_owned(), r"src\app".to_owned()], Vec::new()],
            other: serde_json::Map::new(),
        }],
        active: 0,
        workspace: Some(SessionWorkspace {
            name: "Work".to_owned(),
            tabs: vec![0],
            other: serde_json::Map::new(),
        }),
        other: serde_json::Map::new(),
    };
    let settings = Settings {
        show_hidden: true,
        session: session.clone(),
        session_windows: vec![SessionWindow {
            session,
            place: Some(place.clone()),
            taskbar: None,
        }],
        window: Some(place),
        properties_window: Some(PropertiesPlace {
            x: 5.,
            y: 6.,
            width: 500.,
            height: Some(400.),
            scale: Some(1.5),
            other: serde_json::Map::new(),
        }),
        remote_places: vec![RemotePlace {
            url: PathBuf::from("sftp://a@nas"),
            key_file: Some(PathBuf::from(r"C:\k\id_ed25519")),
            other: serde_json::Map::new(),
        }],
        column_widths: ColumnWidths {
            name: Some(300),
            ..ColumnWidths::default()
        },
        column_view_widths: ColumnViewWidths {
            parent: Some(200),
            ..ColumnViewWidths::default()
        },
        mft_list: [(
            r"C:\".to_owned(),
            TableTime {
                ms: 900,
                done: true,
                other: serde_json::Map::new(),
            },
        )]
        .into(),
        ..Settings::default()
    };
    let tmp_dir = tempfile::tempdir().unwrap();
    let path = tmp_dir.path().join("settings.json");
    save(&path, &settings).unwrap();
    let first = std::fs::read(&path).unwrap();

    let value: serde_json::Value = serde_json::from_slice(&first).unwrap();
    let keys = |pointer: &str| -> Vec<String> {
        let mut keys: Vec<String> = value
            .pointer(pointer)
            .and_then(serde_json::Value::as_object)
            .unwrap()
            .keys()
            .cloned()
            .collect();
        keys.sort();
        keys
    };
    // A pinned tab's name and the folders expanded in its panes (written only when it has
    // them, as here).
    let tab = [
        "active_pane",
        "expanded",
        "name",
        "page",
        "panes",
        "pinned",
        "ratio",
        "synced",
    ];
    let place = ["height", "maximized", "width", "x", "y"];
    assert_eq!(keys("/session"), ["active", "tabs", "workspace"]);
    assert_eq!(keys("/session/tabs/0"), tab);
    assert_eq!(keys("/session/workspace"), ["name", "tabs"]);
    assert_eq!(
        keys("/session_windows/0"),
        ["active", "place", "tabs", "workspace"]
    );
    assert_eq!(keys("/session_windows/0/tabs/0"), tab);
    assert_eq!(keys("/session_windows/0/place"), place);
    assert_eq!(keys("/window"), place);
    assert_eq!(
        keys("/properties_window"),
        ["height", "scale", "width", "x", "y"]
    );
    assert_eq!(keys("/remote_places/0"), ["key_file", "url"]);
    assert_eq!(
        keys("/column_widths"),
        [
            "attributes",
            "created",
            "dimensions",
            "extension",
            "length",
            "link_target",
            "location",
            "modified",
            "name",
            "size",
            "type"
        ]
    );
    assert_eq!(keys("/column_view_widths"), ["current", "parent"]);
    assert_eq!(keys("/mft_list/C:\\"), ["done", "ms"]);

    let loaded = load(&path).unwrap();
    assert_eq!(loaded, settings);
    save(&path, &loaded).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), first, "byte for byte");
}

/// What an older version reads of the default grouping: the switch it always had.
#[derive(Deserialize)]
struct GroupSwitch {
    group_rows: bool,
}

/// #1748, #1749: a file from before the default grouping had a column holds the switch
/// only: on groups by the sort's column, off doesn't group, folders aren't kept apart.
#[test]
fn an_old_group_switch_reads_as_the_default_grouping() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    for on in [true, false] {
        std::fs::write(&path, format!(r#"{{"group_rows": {on}}}"#)).unwrap();
        let loaded = load(&path).expect("an older file reads");
        assert_eq!(loaded.group_rows, on);
        assert_eq!(loaded.group_by, None);
        assert!(!loaded.group_folders_own);
        assert_eq!(
            loaded.default_grouping(),
            Grouping {
                on,
                by: None,
                folders_own: false
            }
        );
    }
    // A file that never had it: not grouped.
    std::fs::write(&path, "{}").unwrap();
    assert!(!load(&path).unwrap().default_grouping().on);
}

/// The other way: a file written with a column and folders kept apart still holds the switch
/// as the version before had it, so that version groups by the sort's column (the two new
/// keys are ones it keeps unread, like any later key). A column this version doesn't know
/// reads as the sort's, without costing the rest of the file.
#[test]
fn the_default_grouping_is_readable_by_an_older_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let settings = Settings {
        group_rows: true,
        group_by: Some(SortBy::Created),
        group_folders_own: true,
        ..Settings::default()
    };
    save(&path, &settings).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["group_rows"], true);
    assert_eq!(value["group_by"], "created");
    assert_eq!(value["group_folders_own"], true);
    assert!(
        serde_json::from_slice::<GroupSwitch>(&bytes)
            .unwrap()
            .group_rows,
        "an older version sees the switch on"
    );
    let loaded = load(&path).unwrap();
    assert_eq!(loaded, settings);
    assert_eq!(
        loaded.default_grouping(),
        Grouping {
            on: true,
            by: Some(SortColumn::Created),
            folders_own: true
        }
    );
    // Saved again, byte for byte.
    save(&path, &loaded).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes, "byte for byte");

    // Not grouped: the switch is off there too, whatever column was left.
    let off = Settings {
        group_rows: false,
        group_by: Some(SortBy::Created),
        ..Settings::default()
    };
    save(&path, &off).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert!(
        !serde_json::from_slice::<GroupSwitch>(&bytes)
            .unwrap()
            .group_rows
    );
    assert!(!load(&path).unwrap().default_grouping().on);

    // A later version's column: the sort's, and the rest of the file is kept.
    std::fs::write(
        &path,
        r#"{"group_rows": true, "group_by": "hologram", "show_hidden": true}"#,
    )
    .unwrap();
    let later = load(&path).expect("a later version's column doesn't fail the file");
    assert!(later.show_hidden);
    assert_eq!(
        later.default_grouping(),
        Grouping {
            on: true,
            by: None,
            folders_own: false
        }
    );
}

/// The widths of a zip's two columns are in the file once the user sized them, and gone again
/// with the default width.
#[test]
fn a_zip_s_column_widths_are_written_once_sized() {
    use crate::prefs::Col;
    let mut widths = ColumnWidths::default();
    let written = |widths: &ColumnWidths| serde_json::to_value(widths).unwrap();
    for col in Col::OF_ZIP {
        assert!(written(&widths).get(col.key()).is_none());
        widths.set(col, Some(90));
        let value = written(&widths);
        assert_eq!(value[col.key()], 90);
        assert_eq!(
            serde_json::from_value::<ColumnWidths>(value).unwrap(),
            widths
        );
        widths.set(col, None);
        assert!(written(&widths).get(col.key()).is_none());
    }
}

/// The keys read or written by code of their own are not kept unread: `backdrop` is written
/// once, for Acrylic only, and doesn't bring Acrylic back after it was turned off; the old
/// switches the migrations read and the export marker are dropped.
#[test]
fn handled_keys_are_not_kept_or_written_twice() {
    let tmp_dir = tempfile::tempdir().unwrap();
    let path = tmp_dir.path().join("settings.json");
    std::fs::write(
        &path,
        br#"{
                "material": "mica", "backdrop": "acrylic",
                "open_external_in_tab": false, "this_pc_collapsed": true,
                "use_teracopy": false, "space_quicklook": false,
                "arke_settings_export": 1, "future_switch": true
            }"#,
    )
    .unwrap();
    let mut s = load(&path).unwrap();
    assert_eq!(s.material, Material::Acrylic);
    assert!(!s.single_window);
    assert_eq!(s.collapsed_sections, vec![SidebarSection::ThisPc]);
    assert_eq!(
        s.other.keys().collect::<Vec<_>>(),
        ["future_switch"],
        "only the key nothing reads"
    );

    save(&path, &s).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.matches("\"backdrop\"").count(), 1, "{text}");
    for old in HANDLED_KEYS.iter().filter(|k| **k != BACKDROP_KEY) {
        assert!(!text.contains(old), "{old} in {text}");
    }
    assert_eq!(load(&path).unwrap().material, Material::Acrylic);

    s.material = Material::Mica;
    save(&path, &s).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("backdrop"), "{text}");
    assert_eq!(
        load(&path).unwrap().material,
        Material::Mica,
        "not brought back"
    );
}

/// A file that exists but doesn't parse, even leniently, is copied aside when it is read at
/// startup, before the defaults it gets can be saved over it; a missing or readable file is
/// not copied.
#[test]
fn an_unreadable_file_is_copied_aside_before_anything_is_written() {
    let tmp_dir = tempfile::tempdir().unwrap();
    let path = tmp_dir.path().join("settings.json");
    let copies = || -> Vec<PathBuf> {
        std::fs::read_dir(tmp_dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("settings.json.unreadable-"))
            })
            .collect()
    };
    let broken: [&[u8]; 4] = [
        b"{ broken",
        b"[1, 2]",
        b"null",
        br#"{"show_hidden": "yes", "pinned": ["D:\\x"]}"#,
    ];
    for bytes in broken {
        std::fs::write(&path, bytes).unwrap();
        let (settings, first_run) = read_at_start(&path);
        assert!(!first_run, "a broken file is not a first run");
        assert_eq!(settings, Settings::default());
        let copies = copies();
        assert_eq!(copies.len(), 1, "one copy");
        assert_eq!(std::fs::read(&copies[0]).unwrap(), bytes);
        assert_eq!(
            std::fs::read(&path).unwrap(),
            bytes,
            "the file is left as it was"
        );
        // The defaults saved over it later leave the copy alone.
        save(&path, &settings).unwrap();
        assert_eq!(std::fs::read(&copies[0]).unwrap(), bytes);
        std::fs::remove_file(&copies[0]).unwrap();
    }

    std::fs::remove_file(&path).unwrap();
    let (settings, first_run) = read_at_start(&path);
    assert!(first_run, "no file: a first run");
    assert_eq!(settings, Settings::default());
    std::fs::write(&path, br#"{"show_hidden": true, "material": "glass"}"#).unwrap();
    let (settings, first_run) = read_at_start(&path);
    assert!(settings.show_hidden && !first_run);
    assert!(
        copies().is_empty(),
        "nothing copied for a missing or readable file"
    );
}

/// What 0.11.0 wrote for `settings`: this version's file without the `version` it added (and
/// no kept keys, which 0.11.0 didn't have).
fn as_0_11_0_wrote(settings: &Settings) -> serde_json::Value {
    assert!(settings.other.is_empty());
    let mut value = serde_json::to_value(settings).unwrap();
    downgrade_material(&mut value);
    value.as_object_mut().unwrap().remove("version");
    // Through text, as a file is read.
    serde_json::from_slice(&serde_json::to_vec_pretty(&value).unwrap()).unwrap()
}

/// Files of 0.10 and of 0.11 with Acrylic load as they did, through the migrations of a file
/// without a version, and save the same apart from the `version` now written, in a file 0.10
/// still reads.
#[test]
#[cfg_attr(not(windows), ignore = "UNC paths")]
fn files_of_0_10_and_0_11_load_and_save_as_before() {
    let p = PathBuf::from;
    let place = WindowPlace {
        x: 10.,
        y: 20.,
        width: 1200.,
        height: 800.,
        maximized: true,
        other: serde_json::Map::new(),
    };
    let session = Session {
        tabs: vec![SessionTab {
            panes: vec![p(r"D:\projects"), p(r"D:\notes")],
            active_pane: 1,
            ratio: 0.5,
            pinned: true,
            name: None,
            synced: false,
            home: false,
            page: Some(SessionPage::Settings),
            expanded: Vec::new(),
            other: serde_json::Map::new(),
        }],
        active: 0,
        workspace: None,
        other: serde_json::Map::new(),
    };
    let v0_11 = Settings {
        material: Material::Acrylic,
        tint: Tint::Paper,
        accent: Accent::Color(0x0078d4),
        theme: ThemeMode::Dark,
        dark_shade: DarkShade::Gray,
        density: Density::Comfortable,
        tab_layout: TabLayout::Horizontal,
        new_tab: NewTabAction::Home,
        last_tab: LastTabAction::Home,
        hidden_sections: vec![SidebarSection::Shelf],
        collapsed_sections: vec![SidebarSection::ThisPc],
        search_default: crate::explorer::scope::Scope::Subfolders,
        status_chip: false,
        start_location: StartLocation::LastSession,
        sort_by: SortBy::Modified,
        folders: FolderOrder::AlwaysFirst,
        default_view: ViewMode::Columns,
        nav_scope: NavScope::WithinTab,
        language: Language::of("ja").unwrap(),
        update_channel_choice: Some(crate::build_info::Channel::Rc),
        pinned: vec![p(r"D:\projects")],
        favorites: Some(vec![p(r"C:\Users\u\Desktop")]),
        recent: vec![p(r"D:\projects"), p(r"C:\Users\u")],
        net_places: vec![p(r"\\nas\docs")],
        column_widths: ColumnWidths {
            name: Some(320),
            ..ColumnWidths::default()
        },
        menu_pin_owners: [("Edit".to_owned(), "verb:Edit".to_owned())].into(),
        session: session.clone(),
        session_windows: vec![SessionWindow {
            session,
            place: Some(place.clone()),
            taskbar: None,
        }],
        window: Some(place),
        ..Settings::default()
    };
    // 0.10: no Acrylic, no Shelf, and none of the fields 0.11 added.
    let v0_10 = Settings {
        material: Material::MicaAlt,
        hidden_sections: vec![SidebarSection::Network],
        search_default: crate::explorer::scope::Scope::default(),
        status_chip: true,
        taskbar_pins_id: None,
        ..v0_11.clone()
    };
    let mut file_0_10 = as_0_11_0_wrote(&v0_10);
    for added in ["search_default", "status_chip", "taskbar_pins_id"] {
        file_0_10.as_object_mut().unwrap().remove(added);
    }
    let file_0_11 = as_0_11_0_wrote(&v0_11);
    assert_eq!(file_0_11["material"], "mica");
    assert_eq!(file_0_11["backdrop"], "acrylic");

    let tmp_dir = tempfile::tempdir().unwrap();
    let path = tmp_dir.path().join("settings.json");
    for (file, expected) in [(file_0_10, v0_10), (file_0_11, v0_11)] {
        std::fs::write(&path, serde_json::to_vec_pretty(&file).unwrap()).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded, expected);
        assert_eq!(loaded.version, SETTINGS_VERSION);
        save(&path, &loaded).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(
            serde_json::from_slice::<Look010>(&bytes).is_ok(),
            "0.10 reads it"
        );
        let mut saved: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let version = saved.as_object_mut().unwrap().remove("version");
        assert_eq!(version, Some(SETTINGS_VERSION.into()));
        assert_eq!(saved, as_0_11_0_wrote(&expected));
        assert_eq!(load(&path), Some(loaded));
    }
}

/// The migrations run for a file below this version only; a file of this version or later
/// is read as it is, and a later number is kept.
#[test]
fn migrations_run_only_for_older_files() {
    let read = |json: &[u8]| parse_settings(json, Path::new("settings.json")).unwrap();
    let old = read(br#"{"open_external_in_tab": false, "menu_pin_owners": {"x": "-"}}"#);
    assert!(!old.single_window);
    assert_eq!(old.menu_pin_owners["x"], "");
    assert_eq!(old.version, SETTINGS_VERSION, "migrated to this version");
    let current =
        read(br#"{"version": 2, "open_external_in_tab": false, "menu_pin_owners": {"x": "-"}}"#);
    assert!(current.single_window);
    assert_eq!(current.menu_pin_owners["x"], "-");
    assert!(current.other.is_empty(), "the old key is still dropped");
    assert_eq!(read(br#"{"version": 7}"#).version, 7);
    assert_eq!(
        Settings::default().version,
        SETTINGS_VERSION,
        "new settings"
    );
    assert_eq!(MIGRATIONS.len(), SETTINGS_VERSION as usize);
}

/// Version 2 to 3: the order dragged to in Settings by 0.13 becomes the layout that draws the
/// menus as before, and stays for 0.13 to read; a file that has a layout keeps it (#1431).
#[test]
fn the_old_menu_order_becomes_the_layout() {
    let read = |json: &[u8]| parse_settings(json, Path::new("settings.json")).unwrap();
    let old = read(br#"{"version": 2, "menu_order": ["properties", "open"]}"#);
    assert_eq!(old.menu_order, ["properties", "open"]);
    assert_eq!(
        old.menu_layout,
        crate::menu_layout::from_old_order(&old.menu_order)
    );
    assert!(old.menu_layout.iter().any(|t| t == "properties"));
    assert!(
        read(br#"{"version": 2}"#).menu_layout.is_empty(),
        "the menus as built"
    );
    let new = read(br#"{"version": 3, "menu_order": ["properties"], "menu_layout": ["open"]}"#);
    assert_eq!(new.menu_layout, ["open"]);
    // "Compress" turned off took the extract rows with it; now they are two.
    let old = read(br#"{"version": 2, "menu_hidden": ["archive"]}"#);
    assert_eq!(old.menu_hidden, ["archive", "extract"]);
    let new = read(br#"{"version": 3, "menu_hidden": ["archive"]}"#);
    assert_eq!(new.menu_hidden, ["archive"]);
}

/// Thumbnails on network locations are on by default, and a file written while they were off
/// has them on once; turning them off after that stays, in the file an older version reads
/// and saves with the same version number (#1606).
#[test]
fn network_thumbnails_are_switched_on_once() {
    let read = |json: &str| parse_settings(json.as_bytes(), Path::new("settings.json")).unwrap();
    assert!(Settings::default().network_thumbnails);
    for old in [
        r#"{"network_thumbnails": false}"#,
        r#"{"version": 1, "network_thumbnails": false}"#,
        r#"{"version": 2, "network_thumbnails": false}"#,
        r#"{"version": 3, "network_thumbnails": false}"#,
    ] {
        let loaded = read(old);
        assert!(loaded.network_thumbnails, "{old}");
        assert_eq!(loaded.version, SETTINGS_VERSION, "{old}");
    }
    assert!(
        !read(r#"{"version": 4, "network_thumbnails": false}"#).network_thumbnails,
        "turned off since: stays off"
    );
    assert!(
        !read(r#"{"version": 9, "network_thumbnails": false}"#).network_thumbnails,
        "a later version's file is read as it is"
    );

    // Turned off by the user in a migrated file, and saved: read again, it is off.
    let tmp_dir = tempfile::tempdir().unwrap();
    let path = tmp_dir.path().join("settings.json");
    std::fs::write(&path, br#"{"version": 2, "network_thumbnails": false}"#).unwrap();
    let mut settings = load(&path).unwrap();
    assert!(settings.network_thumbnails);
    settings.network_thumbnails = false;
    save(&path, &settings).unwrap();
    let again = load(&path).unwrap();
    assert!(!again.network_thumbnails);
    // What an older version reads: the same switch, and a number it keeps (it takes a higher
    // one as it is), so it never runs this step.
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["network_thumbnails"], false);
    assert!(saved["version"].as_u64().unwrap() >= 4);
}

/// Names saved under the path keys of version 1 (a drive root as `z:`, a `\\?\` path, letter
/// case) are found after loading, and a drive root stays `z:` so older versions still find it;
/// a file already at version 2 is read as it is.
#[cfg(windows)]
#[test]
fn path_keyed_maps_are_keyed_again() {
    let read = |json: &str| parse_settings(json.as_bytes(), Path::new("settings.json")).unwrap();
    let old = read(
        r#"{
                "version": 1,
                "place_names": {
                    "z:": "Media",
                    "\\\\?\\z:": "Media (verbatim)",
                    "\\\\?\\c:\\users\\me\\nas": "Verbatim",
                    "\\\\?\\unc\\nas\\docs": "Docs (verbatim)",
                    "\\\\nas\\docs": "Docs",
                    "sftp://nas/Home": "Home"
                },
                "favorite_names": {"C:\\Work": "Work"},
                "pinned": ["D:", "C:\\Work"],
                "search_excluded": ["e:"]
            }"#,
    );
    assert_eq!(old.version, SETTINGS_VERSION);
    assert_eq!(old.place_name(Path::new(r"Z:\")), Some("Media"));
    assert_eq!(
        old.place_names["z:"], "Media",
        "a renamed drive keeps the key older versions look up"
    );
    assert!(!old.place_names.contains_key(r"z:\"));
    assert_eq!(
        old.place_name(Path::new(r"C:\Users\Me\NAS")),
        Some("Verbatim")
    );
    assert_eq!(
        old.place_name(Path::new(r"\\NAS\Docs\")),
        Some("Docs"),
        "the key a lookup found before wins"
    );
    assert_eq!(old.place_name(Path::new("sftp://nas/Home")), Some("Home"));
    assert_eq!(old.place_name(Path::new("sftp://nas/home")), None);
    assert_eq!(old.place_names.len(), 4);
    assert_eq!(old.favorite_name(Path::new(r"c:\work\")), Some("Work"));
    assert_eq!(
        old.pinned,
        [PathBuf::from(r"D:\"), PathBuf::from(r"C:\Work")]
    );
    assert_eq!(old.search_excluded, [PathBuf::from(r"e:\")]);

    let current =
        read(r#"{"version": 2, "place_names": {"z:": "Media", "Y:/": "Mixed"}, "pinned": ["D:"]}"#);
    assert_eq!(
        current.place_names["z:"], "Media",
        "a version 2 file keeps a drive root under `z:`, the old key"
    );
    assert_eq!(current.place_name(Path::new(r"Z:\")), Some("Media"));
    assert_eq!(current.place_names["Y:/"], "Mixed", "not migrated again");
    assert_eq!(current.pinned, [PathBuf::from("D:")]);

    // Renaming a drive now writes the old key too.
    let mut renamed = Settings::default();
    renamed.rename_place(Path::new(r"X:\"), "Backup", "");
    assert_eq!(renamed.place_names["x:"], "Backup");
}

/// A backup exported from a later version's settings keeps its unknown keys and version
/// through export and import; Acrylic survives a backup too.
#[test]
fn a_backup_of_a_later_versions_settings_keeps_its_unknown_keys() {
    let future = parse_settings(FUTURE.as_bytes(), Path::new("settings.json")).unwrap();
    let bytes = export_json(&future).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["future_switch"], true);
    assert_eq!(value["future_look"], future_keys()["future_look"]);
    assert_eq!(value["version"], 99);
    assert!(value.get(EXPORT_MARK).is_some());

    let back = parse_export(&bytes).unwrap();
    assert_eq!(back.other, future_keys(), "without the export marker");
    assert_eq!(back.version, 99);
    assert!(back.show_hidden && back.density == Density::Compact);
    let applied = Settings::default().imported(back);
    assert_eq!(applied.other, future_keys());
    assert_eq!(applied.version, 99);

    let acrylic = Settings {
        material: Material::Acrylic,
        ..Settings::default()
    };
    let back = parse_export(&export_json(&acrylic).unwrap()).unwrap();
    assert_eq!(back.material, Material::Acrylic);
    assert!(back.other.is_empty());
}

/// Reads `json` as a settings object, the way the file is read.
fn from<T: serde::de::DeserializeOwned>(json: serde_json::Value) -> T {
    serde_json::from_value(json).unwrap()
}

/// A session built from the tabs on screen keeps the unknown keys of the session it replaces:
/// its own, each tab's (found by its folders, wherever it moved), and its workspace's.
#[test]
fn a_rebuilt_session_keeps_the_saved_unknown_keys() {
    let saved: Session = from(serde_json::json!({
        "tabs": [
            {"panes": ["C:\\a"], "color": "red"},
            {"panes": ["C:\\b"], "group": 2},
        ],
        "active": 0,
        "workspace": {"name": "Work", "tabs": [0], "icon": "star"},
        "layout": "grid",
    }));
    let mut rebuilt: Session = from(serde_json::json!({
        "tabs": [
            {"panes": ["C:\\b"]},
            {"panes": ["C:\\c"]},
            {"panes": ["C:\\a"], "color": "blue"},
        ],
        "active": 1,
        "workspace": {"name": "Work", "tabs": [2]},
    }));
    rebuilt.keep_unknown_keys_of(&saved);
    assert_eq!(rebuilt.other["layout"], "grid");
    assert_eq!(rebuilt.tabs[0].other["group"], 2);
    assert!(rebuilt.tabs[1].other.is_empty());
    // A key the rebuilt tab has is its own.
    assert_eq!(rebuilt.tabs[2].other["color"], "blue");
    assert_eq!(rebuilt.workspace.unwrap().other["icon"], "star");
}

/// Two tabs on the same folder each take one saved tab's keys, and a workspace that was
/// renamed takes none.
#[test]
fn saved_keys_go_to_one_tab_each_and_not_to_another_workspace() {
    let saved: Session = from(serde_json::json!({
        "tabs": [{"panes": ["C:\\a"], "n": 1}, {"panes": ["C:\\a"], "n": 2}],
        "active": 0,
        "workspace": {"name": "Old", "tabs": [0], "icon": "star"},
    }));
    let mut rebuilt: Session = from(serde_json::json!({
        "tabs": [{"panes": ["C:\\a"]}, {"panes": ["C:\\a"]}, {"panes": ["C:\\a"]}],
        "active": 0,
        "workspace": {"name": "New", "tabs": [0]},
    }));
    rebuilt.keep_unknown_keys_of(&saved);
    assert_eq!(rebuilt.tabs[0].other["n"], 1);
    assert_eq!(rebuilt.tabs[1].other["n"], 2);
    assert!(rebuilt.tabs[2].other.is_empty());
    assert!(rebuilt.workspace.unwrap().other.is_empty());
}

/// Each open window keeps the keys of the saved window that shares a tab with it: the
/// window's own (kept in its session's map) and its place's.
#[test]
fn open_windows_keep_the_keys_of_the_saved_window_they_share_a_tab_with() {
    let saved: Vec<SessionWindow> = from(serde_json::json!([
        {
            "tabs": [{"panes": ["C:\\a"]}], "active": 0, "monitor": "left",
            "place": {"x": 0.0, "y": 0.0, "width": 800.0, "height": 600.0, "snapped": true},
        },
        {
            "tabs": [{"panes": ["C:\\b"], "color": "red"}], "active": 0, "monitor": "right",
            "place": {"x": 900.0, "y": 0.0, "width": 800.0, "height": 600.0, "snapped": false},
        },
    ]));
    let mut open: Vec<SessionWindow> = from(serde_json::json!([
        {
            "tabs": [{"panes": ["C:\\c"]}, {"panes": ["C:\\b"]}], "active": 0,
            "place": {"x": 10.0, "y": 0.0, "width": 800.0, "height": 600.0},
        },
        {"tabs": [{"panes": ["C:\\d"]}], "active": 0},
    ]));
    SessionWindow::keep_unknown_keys_of(&mut open, &saved);
    assert_eq!(open[0].session.other["monitor"], "right");
    assert_eq!(open[0].session.tabs[1].other["color"], "red");
    let place = open[0].place.as_ref().unwrap();
    assert_eq!(
        (place.x, &place.other["snapped"]),
        (10.0, &serde_json::json!(false))
    );
    assert!(open[1].session.other.is_empty());
}

/// A drive's table time learned anew keeps the keys the saved one had.
#[test]
fn a_learned_table_time_keeps_the_saved_unknown_keys() {
    let mut times = std::collections::BTreeMap::from([(
        "C:\\".to_owned(),
        from::<TableTime>(serde_json::json!({"ms": 50, "done": false, "disk": "ssd"})),
    )]);
    let took: TableTime = from(serde_json::json!({"ms": 40, "done": true}));
    TableTime::learn(&mut times, "C:\\".to_owned(), took);
    assert_eq!(times["C:\\"].ms, 40);
    assert_eq!(times["C:\\"].other["disk"], "ssd");
}

/// Signing in to a saved remote place again keeps the keys it was saved with.
#[test]
fn a_remote_place_saved_again_keeps_its_unknown_keys() {
    let mut settings = Settings {
        remote_places: vec![
            from(serde_json::json!({"url": "sftp://me@a/", "label": "A"})),
            from(serde_json::json!({"url": "sftp://me@b/", "port_knock": [1, 2]})),
        ],
        ..Settings::default()
    };
    settings.save_remote_place(from(serde_json::json!({"url": "sftp://me@b/"})));
    let urls: Vec<_> = settings
        .remote_places
        .iter()
        .map(|p| p.url.clone())
        .collect();
    assert_eq!(
        urls,
        [PathBuf::from("sftp://me@b/"), PathBuf::from("sftp://me@a/")]
    );
    assert_eq!(
        settings.remote_places[0].other["port_knock"],
        serde_json::json!([1, 2])
    );
    assert_eq!(settings.remote_places[1].other["label"], "A");
}
