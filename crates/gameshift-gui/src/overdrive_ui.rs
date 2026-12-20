//! OverDrive check and switch, shared by Performances › Réglages and the fan card.
//!
//! The state is read without privileges (driver mask, GameShift's modprobe file);
//! switching goes through the controller with Polkit and takes effect at next boot.
use adw::prelude::*;
use gameshift_control::overdrive::{state, State};
use gtk::{gio, glib};
use std::time::Duration;

/// Title, explanation and the action offered, or `None` when nothing needs saying.
fn describe(state: &State) -> Option<(&'static str, String, Option<bool>)> {
    match state {
        State::Absent | State::Active => None,
        State::Inactive => Some((
            "OverDrive désactivé",
            "Le pilote AMD n’autorise pas encore les réglages avancés : ventilation des RX 7000 et plus récentes, fréquences et tension. GameShift peut l’activer ; un redémarrage sera nécessaire.".into(),
            Some(true),
        )),
        State::PendingReboot => Some((
            "Redémarrage nécessaire",
            "L’OverDrive sera actif après le prochain redémarrage de l’ordinateur.".into(),
            Some(false),
        )),
        State::PendingOff => Some((
            "OverDrive désactivé au prochain démarrage",
            "Les réglages avancés restent disponibles jusqu’au redémarrage.".into(),
            None,
        )),
        State::Elsewhere(place) => Some((
            "OverDrive désactivé",
            format!("Le masque du pilote AMD est défini ailleurs ({place}) : c’est à cet endroit qu’il faut l’activer."),
            None,
        )),
    }
}

/// Ask, then switch OverDrive through the controller. `status` receives the outcome.
pub fn confirm(button: &impl IsA<gtk::Widget>, enable: bool, status: &gtk::Label) {
    let (message, detail, accept) = if enable {
        (
            "Activer l’OverDrive ?",
            "GameShift ajoute une option au pilote AMD (fichier /etc/modprobe.d/99-gameshift-overdrive.conf) et régénère l’image de démarrage. \
             Après le redémarrage, la ventilation, les fréquences et la tension deviennent réglables. \
             Ces réglages restent à utiliser avec prudence : une mauvaise valeur peut rendre le système instable.",
            "Activer",
        )
    } else {
        (
            "Annuler l’activation de l’OverDrive ?",
            "Le fichier ajouté par GameShift est retiré et l’image de démarrage régénérée. Rien ne change avant le redémarrage.",
            "Annuler l’activation",
        )
    };
    let dialog = gtk::AlertDialog::builder()
        .modal(true)
        .message(message)
        .detail(detail)
        .buttons(["Retour", accept])
        .cancel_button(0)
        .default_button(0)
        .build();
    let parent = button.root().and_downcast::<gtk::Window>();
    let status = status.clone();
    dialog.choose(parent.as_ref(), None::<&gio::Cancellable>, move |answer| {
        if answer != Ok(1) {
            return;
        }
        status.set_text("Autorisation et régénération de l’image de démarrage… (peut prendre une minute)");
        crate::profiles_page::task(&status, move || {
            gameshift_profiles::set_overdrive(enable)?;
            Ok(if enable {
                "✓ OverDrive activé : redémarrez l’ordinateur pour en profiter.".into()
            } else {
                "✓ Activation annulée : l’OverDrive restera désactivé.".into()
            })
        });
    });
}

/// Card shown at the top of Réglages while OverDrive is not active. Follows the state.
pub fn card() -> gtk::Box {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 10);
    card.add_css_class("gs-dash-card");
    let title = gtk::Label::new(None);
    title.set_xalign(0.);
    title.add_css_class("gs-dash-title");
    let text = gtk::Label::new(None);
    text.set_xalign(0.);
    text.set_wrap(true);
    text.add_css_class("gs-dash-muted");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let status = gtk::Label::new(None);
    status.set_xalign(0.);
    status.set_wrap(true);
    status.set_hexpand(true);
    status.add_css_class("gs-dash-muted");
    let action = gtk::Button::new();
    action.set_valign(gtk::Align::Center);
    row.append(&status);
    row.append(&action);
    card.append(&title);
    card.append(&text);
    card.append(&row);
    let enable = std::rc::Rc::new(std::cell::Cell::new(true));
    {
        let (enable, status) = (enable.clone(), status.clone());
        action.connect_clicked(move |button| confirm(button, enable.get(), &status));
    }
    let refresh = {
        let card = card.clone();
        move || {
            match describe(&state()) {
                None => card.set_visible(false),
                Some((heading, body, offer)) => {
                    card.set_visible(true);
                    title.set_text(heading);
                    text.set_text(&body);
                    action.set_visible(offer.is_some());
                    if let Some(on) = offer {
                        enable.set(on);
                        action.set_label(if on { "Activer l’OverDrive…" } else { "Annuler l’activation" });
                        action.remove_css_class("gs-dash-apply");
                        if on {
                            action.add_css_class("gs-dash-apply");
                        }
                    }
                }
            }
        }
    };
    refresh();
    let weak = card.downgrade();
    glib::timeout_add_local(Duration::from_secs(2), move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        refresh();
        glib::ControlFlow::Continue
    });
    card
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_state_has_plain_words_and_the_right_action() {
        assert!(describe(&State::Active).is_none());
        assert!(describe(&State::Absent).is_none());
        assert_eq!(describe(&State::Inactive).unwrap().2, Some(true));
        assert_eq!(describe(&State::PendingReboot).unwrap().2, Some(false));
        assert_eq!(describe(&State::Elsewhere("ligne de démarrage du noyau".into())).unwrap().2, None);
    }
}

#[cfg(test)]
mod capture {
    #[test]
    #[ignore = "Explicit GTK capture only; requires GAMESHIFT_OVERDRIVE_VISUAL_TEST=<dir> and a display"]
    fn overdrive_capture() {
        let Ok(directory) = std::env::var("GAMESHIFT_OVERDRIVE_VISUAL_TEST") else { return };
        crate::capture_util::init();
        use adw::prelude::*;
        let view = gtk::Box::new(gtk::Orientation::Vertical, 14);
        view.add_css_class("gs-dash");
        // Real state of this machine (OverDrive off on the capture host).
        view.append(&super::card());
        let mut catalog = crate::capture_util::rx7000();
        catalog.curve = None;
        catalog.scalars.retain(|s| !matches!(s.target, gameshift_control::ScalarTarget::Fan { .. }));
        catalog.unavailable.push(gameshift_control::OVERDRIVE_FAN_ONLY.into());
        let stack = gtk::Stack::new();
        let fan = crate::fan_card::FanCard::new(&stack);
        fan.build_for_capture(catalog);
        fan.update(Some(587.), Some(15.), Some(41.));
        view.append(&fan.widget);
        crate::capture_util::save(&view, &format!("{directory}/overdrive.png"), 760, &["gs-gpu"]);
    }
}
