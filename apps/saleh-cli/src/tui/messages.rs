use std::borrow::Cow;

use clap::ValueEnum;
use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum Language {
    En,
    Id,
}

impl Language {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Id => "id",
        }
    }
}

pub(super) struct Messages {
    english: FluentBundle<FluentResource>,
    translation: Option<FluentBundle<FluentResource>>,
}

impl Messages {
    pub(super) fn new(language: Language) -> Self {
        Self {
            english: bundle("en", include_str!("en.ftl")),
            translation: match language {
                Language::En => None,
                Language::Id => Some(bundle("id", include_str!("id.ftl"))),
            },
        }
    }

    pub(super) fn indonesian(&self) -> bool {
        self.translation.is_some()
    }

    pub(super) fn text<'a>(&'a self, key: &'a str) -> Cow<'a, str> {
        self.format(key, &[])
    }

    pub(super) fn format<'a>(&'a self, key: &'a str, values: &[(&str, &str)]) -> Cow<'a, str> {
        let mut args = FluentArgs::new();
        for (name, value) in values {
            args.set(*name, *value);
        }
        self.translation
            .iter()
            .chain(std::iter::once(&self.english))
            .find_map(|bundle| {
                let pattern = bundle.get_message(key)?.value()?;
                let mut errors = Vec::new();
                let value = bundle.format_pattern(pattern, Some(&args), &mut errors);
                errors.is_empty().then_some(value)
            })
            .unwrap_or(Cow::Borrowed(key))
    }
}

fn bundle(language: &str, source: &str) -> FluentBundle<FluentResource> {
    let resource = FluentResource::try_new(source.to_owned()).expect("valid bundled messages");
    let mut bundle = FluentBundle::new(vec![language.parse().expect("valid bundled locale")]);
    bundle.add_resource(resource).expect("unique message IDs");
    bundle.set_use_isolating(false);
    bundle
}
