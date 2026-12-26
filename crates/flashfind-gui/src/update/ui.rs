//! What the window shows about new versions: a strip above the status bar
//! when there is something to say, and a section of the settings.

use chrono::{Local, TimeZone};
use eframe::egui::{self, RichText, Ui};

use super::feed::Version;
use super::{News, Offer, Phase, Updater, View};
use crate::i18n::{french_month, tr, Language};
use crate::theme::Palette;

/// Something for the window to do.
pub enum Action {
    /// Open a page in the browser.
    Open(String),
}

/// `received` of `size` bytes as a fraction.
fn fraction(received: u64, size: u64) -> f32 {
    if size == 0 {
        0.0
    } else {
        (received as f64 / size as f64).clamp(0.0, 1.0) as f32
    }
}

/// Is there anything for the strip above the status bar to say?
pub fn notice_wanted(view: &View) -> bool {
    if matches!(view.news, Some(News::NotUpdated(_))) {
        return true;
    }
    match &view.phase {
        Phase::Available(_) => !view.skipped && !view.put_off,
        Phase::InstallFailed(..) => !view.put_off,
        Phase::Fetching(..) | Phase::Installing(..) => true,
        Phase::Unknown | Phase::Newest | Phase::LookFailed(_) => false,
    }
}

/// The strip above the status bar.
pub fn notice(
    ui: &mut Ui,
    updater: &Updater,
    view: &View,
    palette: &Palette,
    lang: Language,
) -> Option<Action> {
    let mut action = None;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if let Some(News::NotUpdated(version)) = &view.news {
            ui.label(RichText::new(match lang {
                Language::English => format!(
                    "FlashFind {version} could not be installed; this is still version {}.",
                    Version::current()
                ),
                Language::French => format!(
                    "FlashFind {version} n’a pas pu être installé ; la version actuelle reste {}.",
                    Version::current()
                ),
            }));
            if ui
                .button(tr(
                    lang,
                    "Open the download page",
                    "Ouvrir la page de téléchargement",
                ))
                .clicked()
            {
                action = Some(Action::Open(updater.downloads().to_string()));
            }
            if ui.button("OK").clicked() {
                updater.dismiss_news();
            }
            return;
        }
        match &view.phase {
            Phase::Available(offer) => action = offer_line(ui, updater, offer, lang),
            Phase::Fetching(offer, received) => {
                let size = offer.package.as_ref().map_or(0, |package| package.size);
                ui.spinner();
                ui.label(match lang {
                    Language::English => format!("Downloading FlashFind {}", offer.version),
                    Language::French => format!("Téléchargement de FlashFind {}", offer.version),
                });
                ui.add(
                    egui::ProgressBar::new(fraction(*received, size))
                        .desired_width(160.0)
                        .show_percentage(),
                );
                if ui.button(tr(lang, "Cancel", "Annuler")).clicked() {
                    updater.cancel();
                }
            }
            Phase::Installing(offer) => {
                ui.spinner();
                ui.label(match lang {
                    Language::English => format!(
                        "Installing FlashFind {}. It starts again in a moment.",
                        offer.version
                    ),
                    Language::French => format!(
                        "Installation de FlashFind {}. L’application redémarrera dans un instant.",
                        offer.version
                    ),
                });
            }
            Phase::InstallFailed(offer, why) => {
                ui.label(
                    RichText::new(match lang {
                        Language::English => {
                            format!("FlashFind {} could not be installed: {why}.", offer.version)
                        }
                        Language::French => {
                            format!("Impossible d’installer FlashFind {} : {why}.", offer.version)
                        }
                    })
                    .color(palette.warning),
                );
                if ui.button(tr(lang, "Try again", "Réessayer")).clicked() {
                    updater.install();
                }
                if ui
                    .button(tr(
                        lang,
                        "Open the download page",
                        "Ouvrir la page de téléchargement",
                    ))
                    .clicked()
                {
                    action = Some(Action::Open(updater.downloads().to_string()));
                }
                if ui.button(tr(lang, "Not now", "Plus tard")).clicked() {
                    updater.later();
                }
            }
            Phase::Unknown | Phase::Newest | Phase::LookFailed(_) => {}
        }
    });
    ui.add_space(2.0);
    action
}

fn offer_line(ui: &mut Ui, updater: &Updater, offer: &Offer, lang: Language) -> Option<Action> {
    let mut action = None;
    ui.label(
        RichText::new(match lang {
            Language::English => format!("FlashFind {} is available.", offer.version),
            Language::French => format!("FlashFind {} est disponible.", offer.version),
        })
        .strong(),
    );
    offer_buttons(ui, updater, offer, &mut action, lang);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if ui
            .button(tr(lang, "Later", "Plus tard"))
            .on_hover_text(tr(
                lang,
                "Say so again the next time FlashFind starts.",
                "Le rappeler au prochain démarrage de FlashFind.",
            ))
            .clicked()
        {
            updater.later();
        }
        if ui
            .button(tr(lang, "Skip this version", "Ignorer cette version"))
            .on_hover_text(tr(
                lang,
                "Say nothing until there is a version after this one.",
                "Ne rien afficher jusqu’à la sortie d’une version plus récente.",
            ))
            .clicked()
        {
            updater.skip();
        }
    });
    action
}

/// The buttons that get an offered version: installed by the program
/// itself where it can, otherwise fetched by hand.
fn offer_buttons(
    ui: &mut Ui,
    updater: &Updater,
    offer: &Offer,
    action: &mut Option<Action>,
    lang: Language,
) {
    if offer.package.is_some() {
        if ui
            .button(tr(lang, "Install and restart", "Installer et redémarrer"))
            .on_hover_text(tr(
                lang,
                "Fetches the new version, checks that it is the one that was released, \
                 and puts it in place. FlashFind closes and starts again.",
                "Télécharge la nouvelle version, vérifie son authenticité et l’installe. \
                 FlashFind va se fermer puis redémarrer.",
            ))
            .clicked()
        {
            updater.install();
        }
        if ui
            .button(tr(lang, "What\u{2019}s new", "Nouveautés"))
            .clicked()
        {
            *action = Some(Action::Open(offer.page.clone()));
        }
    } else if ui
        .button(tr(
            lang,
            "Open the download page",
            "Ouvrir la page de téléchargement",
        ))
        .on_hover_text(&offer.page)
        .clicked()
    {
        *action = Some(Action::Open(offer.page.clone()));
    }
}

/// "today at 14:02", "on 2 December 2026".
fn when(seconds: u64, lang: Language) -> String {
    use chrono::Datelike;
    let Some(then) = Local.timestamp_opt(seconds as i64, 0).single() else {
        return tr(lang, "some time ago", "il y a quelque temps").to_string();
    };
    let today = then.date_naive() == Local::now().date_naive();
    match lang {
        Language::English => {
            if today {
                then.format("today at %H:%M").to_string()
            } else {
                then.format("on %-d %B %Y").to_string()
            }
        }
        Language::French => {
            if today {
                then.format("aujourd’hui à %H:%M").to_string()
            } else {
                format!(
                    "le {} {} {}",
                    then.day(),
                    french_month(then.month()),
                    then.year()
                )
            }
        }
    }
}

/// The section of the settings.
pub fn settings_section(
    ui: &mut Ui,
    updater: &Updater,
    palette: &Palette,
    lang: Language,
) -> Option<Action> {
    let view = updater.view();
    let mut action = None;
    let small = |text: String, color: egui::Color32| RichText::new(text).color(color).size(12.0);

    let mut automatic = view.automatic;
    if ui
        .checkbox(
            &mut automatic,
            tr(
                lang,
                "Look for new versions",
                "Rechercher les nouvelles versions",
            ),
        )
        .on_hover_text(match lang {
            Language::English => format!(
                "Once a day, FlashFind asks {} which version is the newest. The request says \
                 which version of FlashFind is asking, and nothing else. It is the only thing \
                 FlashFind ever sends anywhere. A new version is installed only when you say so.",
                updater.host()
            ),
            Language::French => format!(
                "Une fois par jour, FlashFind demande à {} quelle est la dernière version. La \
                 requête indique uniquement la version de FlashFind utilisée, rien d’autre. \
                 C’est la seule chose que FlashFind envoie sur le réseau. Une nouvelle version \
                 n’est installée que si vous le demandez.",
                updater.host()
            ),
        })
        .changed()
    {
        updater.set_automatic(automatic);
    }
    ui.add_space(2.0);
    // Wrapped: what is said about a version, and the buttons that go with
    // it, can be wider than the dialog.
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                !view.looking && !matches!(view.phase, Phase::Fetching(..) | Phase::Installing(..)),
                egui::Button::new(tr(lang, "Look now", "Vérifier maintenant")),
            )
            .clicked()
        {
            updater.look_now();
        }
        let current = Version::current();
        if view.looking {
            ui.spinner();
            ui.label(small(
                tr(lang, "Looking\u{2026}", "Recherche\u{2026}").to_string(),
                palette.dim,
            ));
            return;
        }
        match &view.phase {
            Phase::Unknown => {
                ui.label(small(
                    match lang {
                        Language::English => format!("This is version {current}."),
                        Language::French => format!("Version actuelle : {current}."),
                    },
                    palette.dim,
                ));
            }
            Phase::Newest => {
                let looked = view
                    .looked_at
                    .map(|secs| when(secs, lang))
                    .unwrap_or_default();
                ui.label(small(
                    match lang {
                        Language::English => {
                            format!("Version {current} is the newest. Looked {looked}.")
                        }
                        Language::French => {
                            format!("La version {current} est à jour. Vérifié {looked}.")
                        }
                    },
                    palette.dim,
                ));
            }
            Phase::Available(offer) => {
                ui.label(small(
                    match lang {
                        Language::English => format!(
                            "This is version {current}; version {} is available.",
                            offer.version
                        ),
                        Language::French => format!(
                            "Version actuelle : {current} ; la version {} est disponible.",
                            offer.version
                        ),
                    },
                    palette.good,
                ));
                offer_buttons(ui, updater, offer, &mut action, lang);
            }
            Phase::Fetching(offer, _) | Phase::Installing(offer) => {
                ui.spinner();
                ui.label(small(
                    match lang {
                        Language::English => {
                            format!("Version {} is on its way in.", offer.version)
                        }
                        Language::French => {
                            format!("La version {} est en cours d’installation.", offer.version)
                        }
                    },
                    palette.dim,
                ));
            }
            Phase::LookFailed(why) => {
                ui.label(small(
                    match lang {
                        Language::English => {
                            format!("Could not look for a new version: {why}.")
                        }
                        Language::French => {
                            format!("Impossible de vérifier les mises à jour : {why}.")
                        }
                    },
                    palette.warning,
                ));
            }
            Phase::InstallFailed(offer, why) => {
                ui.label(small(
                    match lang {
                        Language::English => {
                            format!("Version {} could not be installed: {why}.", offer.version)
                        }
                        Language::French => {
                            format!(
                                "Impossible d’installer la version {} : {why}.",
                                offer.version
                            )
                        }
                    },
                    palette.warning,
                ));
            }
        }
    });
    if !view.signed {
        ui.add_space(2.0);
        ui.label(small(
            tr(
                lang,
                "This build has no key to tell a genuine release by, so it announces new \
                 versions and leaves installing them to you.",
                "Cette compilation ne possède pas de clé de vérification : elle signale les \
                 nouvelles versions et vous laisse le soin de les installer.",
            )
            .to_string(),
            palette.faint,
        ));
    } else if updater.installation().kind().is_none() {
        ui.add_space(2.0);
        let why = if crate::appimage::image().is_some() {
            tr(
                lang,
                "This AppImage is a file, or is in a folder, that you may not change, so \
                 FlashFind announces new versions and leaves installing them to you.",
                "Cette AppImage se trouve dans un emplacement en lecture seule : FlashFind \
                 signale les nouvelles versions et vous laisse le soin de les installer.",
            )
        } else {
            tr(
                lang,
                "This copy of FlashFind was not installed by its setup program or its \
                 install.sh, so it announces new versions and leaves installing them to you.",
                "Cette copie de FlashFind n’a pas été installée via son installeur ou install.sh : \
                 elle signale les nouvelles versions et vous laisse le soin de les installer.",
            )
        };
        ui.label(small(why.to_string(), palette.faint));
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::feed::{Kind, Package};

    fn view(phase: Phase) -> View {
        View {
            phase,
            looking: false,
            automatic: true,
            looked_at: None,
            skipped: false,
            put_off: false,
            news: None,
            signed: true,
        }
    }

    fn offer(version: Version) -> Offer {
        Offer {
            version,
            page: "https://example.org/notes".to_string(),
            package: Some(Package {
                platform: "linux-x86_64".to_string(),
                kind: Kind::Archive,
                url: "https://example.org/a.tar.gz".to_string(),
                size: 10,
                sha256: [0; 32],
            }),
        }
    }

    #[test]
    fn when_the_strip_is_shown() {
        let new = offer(Version(0, 3, 0));
        // Nothing to say.
        assert!(!notice_wanted(&view(Phase::Unknown)));
        assert!(!notice_wanted(&view(Phase::Newest)));
        assert!(!notice_wanted(&view(Phase::LookFailed(
            "no network".into()
        ))));
        // A new version, and what becomes of it.
        assert!(notice_wanted(&view(Phase::Available(new.clone()))));
        assert!(notice_wanted(&view(Phase::Fetching(new.clone(), 3))));
        assert!(notice_wanted(&view(Phase::Installing(new.clone()))));
        assert!(notice_wanted(&view(Phase::InstallFailed(
            new.clone(),
            "why".into()
        ))));
        // Not one that is passed over,
        let mut skipped = view(Phase::Available(new.clone()));
        skipped.skipped = true;
        assert!(!notice_wanted(&skipped));
        // nor one that was put off;
        let mut later = view(Phase::Available(new.clone()));
        later.put_off = true;
        assert!(!notice_wanted(&later));
        let mut later = view(Phase::InstallFailed(new.clone(), "why".into()));
        later.put_off = true;
        assert!(!notice_wanted(&later));
        // but a download that is on its way is always shown.
        let mut fetching = view(Phase::Fetching(new, 3));
        fetching.put_off = true;
        assert!(notice_wanted(&fetching));
        // An installation that did not go through is said, whatever else.
        let mut failed = view(Phase::Newest);
        failed.news = Some(News::NotUpdated(Version(0, 3, 0)));
        assert!(notice_wanted(&failed));
        let mut done = view(Phase::Newest);
        done.news = Some(News::Updated(Version(0, 3, 0)));
        assert!(!notice_wanted(&done));
    }

    #[test]
    fn fractions_and_times() {
        assert_eq!(fraction(0, 0), 0.0);
        assert_eq!(fraction(5, 10), 0.5);
        assert_eq!(fraction(20, 10), 1.0);
        let now = Local::now();
        let said = when(now.timestamp() as u64, Language::English);
        assert!(said.starts_with("today at "), "{said}");
        // A day in 2001.
        let said = when(1_000_000_000, Language::English);
        assert!(said.starts_with("on ") && said.ends_with("2001"), "{said}");
        let said_fr = when(1_000_000_000, Language::French);
        assert!(
            said_fr.starts_with("le ") && said_fr.ends_with("2001"),
            "{said_fr}"
        );
    }
}
