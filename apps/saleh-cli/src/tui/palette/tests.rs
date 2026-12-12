use saleh_reader::{SurahId, VerseNumbering, VerseRef};

use crate::tui::hit::FrameMap;
use crate::tui::messages::{Language, Messages};

use super::{Action, Item, Mode, Palette, Row};

fn id(number: u16) -> SurahId {
    SurahId::try_from(number).unwrap()
}

#[test]
fn ranks_yasin_first_and_offers_only_valid_local_addresses() {
    let messages = Messages::new(Language::Id);
    let items = (1..=114).map(|number| Item::surah(id(number))).collect();
    let mut palette = Palette::new(Mode::QuickOpen, items, None, false, FrameMap::default());

    palette.query = "yas".into();
    palette.refresh(&messages);
    assert!(matches!(palette.selected(), Some(Action::ReadSurah(surah)) if *surah == id(36)));

    let reference = VerseRef::new(VerseNumbering::Kufan, id(2), 255).unwrap();
    for query in ["2:255", "2 255", ":2:255"] {
        palette.query = query.into();
        palette.refresh(&messages);
        assert!(matches!(palette.selected(), Some(Action::ReadAyah(ayah)) if *ayah == reference));
        assert!(
            matches!(palette.rows.selected(), Some(Row::Item(item)) if item.label == "Al-Baqarah")
        );
    }

    for query in ["2:287", ":2:0", "115:1"] {
        palette.query = query.into();
        palette.refresh(&messages);
        assert!(palette.rows.rows.is_empty(), "{query}");
    }

    let mut partial = Palette::new(
        Mode::QuickOpen,
        vec![Item::surah(id(1))],
        Some(id(1)),
        false,
        FrameMap::default(),
    );
    partial.query = "2:255".into();
    partial.refresh(&messages);
    assert!(partial.rows.rows.is_empty());
}

#[test]
fn searches_reciters_locally_and_offers_an_explicit_online_search() {
    let messages = Messages::new(Language::Id);
    let items = vec![
        Item::local_reciter("Mahmoud Khalil Al-Hussary", &messages),
        Item::catalog_reciter("Abdul Basit Abdus Samad", "abdul-basit"),
    ];

    for online in [false, true] {
        let mut palette = Palette::new(
            Mode::QuickOpen,
            items.clone(),
            None,
            online,
            FrameMap::default(),
        );
        palette.query = "@husary".into();
        palette.refresh(&messages);
        assert!(
            matches!(palette.selected(), Some(Action::LocalReciter(name)) if name.contains("Hussary"))
        );

        palette.query = "@basit".into();
        palette.refresh(&messages);
        assert!(
            matches!(palette.selected(), Some(Action::CatalogReciter(code)) if code == "abdul-basit")
        );

        palette.query = "@unlisted".into();
        palette.refresh(&messages);
        assert_eq!(
            matches!(palette.selected(), Some(Action::SearchReciters(query)) if query == "unlisted"),
            online
        );
    }
}
