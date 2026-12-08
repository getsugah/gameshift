# GameShift 0.5.0-alpha.5-20261208

GameShift 0.5.0-alpha.5 — édition du 8 décembre 2026.

Cette préversion refait la **ventilation GPU** pour qu'elle soit simple et qu'elle fonctionne vraiment :

- **Accueil** : carte « Ventilation GPU » avec cinq modes en clair (Automatique, Silencieux, Équilibré, Frais, Vitesse fixe), une phrase d'explication par mode et la vitesse mesurée avant et après « Appliquer ». Si la carte ne suit pas une vitesse fixe, un avertissement l'indique.
- **RX 7000 et plus récentes** : tous les réglages OverDrive sont désormais validés en un seul envoi. Les validations séparées faisaient perdre la courbe, la vitesse minimale ou la température visée quand le Zero RPM était validé ensuite. La vitesse fixe fonctionne aussi quand le firmware renvoie une courbe à 0 °C / 0 %.
- **RX 6000 et antérieures** : ventilation pilotable par `pwm1`, avec une courbe suivie par le contrôleur, 100 % au-delà de 95 °C et retour au pilote à l'arrêt.
- **Performances › Réglages** : trois blocs (Ventilation, Puissance, Réglages avancés repliés), sans cases « Inclure ». Seuls les réglages modifiés sont envoyés.
- **Profils** : trois modes nommés de la même façon partout : « Réglages d'origine », « Un profil, tout le temps », « Selon le jeu lancé ». Le contenu des profils est décrit en clair, et un jeu déjà joué s'associe à un profil depuis une liste.
- **Statistiques de jeu** : seuls les jeux sont enregistrés (Steam, Proton/Wine, dossiers de jeux, jeux ajoutés à la main), plus les applications de bureau.

### Téléchargement

- `GameShift-0.5.0-alpha.5-20261208-x86_64.AppImage` et son SHA-256.
- Archive des sources de cette édition et son SHA-256.
- Inventaire des composants natifs et rapport de validation.

Si les contrôles GPU d'une version précédente sont installés, **Mettre à jour les contrôles GPU** installe le contrôleur de cette version. Cette mise à jour est nécessaire pour les corrections de ventilation. Les anciennes publications sont conservées.

Base Debian 13 x86_64, glibc ≥ 2.41 ; pilotes graphiques et Vulkan fournis par l'hôte. Lancer sans sudo. Les profils Radeon et les statistiques de jeu restent facultatifs.

Construction publique avec remappage des chemins locaux. 223 tests logiciels réussis ; 12 tests opt-in ignorés. Un test de suivi de processus a échoué une fois par effet de timing puis réussi aux relances. Empreintes, notices, bibliothèques natives, base glibc et cinq commandes en lecture seule vérifiées. Ventilation vérifiée sur une RX 7800 XT (vitesse fixe et température visée). Aucune validation matérielle étendue n'est revendiquée.

Logiciel expérimental fourni sans garantie, sous GPL-3.0-or-later ; composants tiers sous leurs licences respectives. Aucun support, maintenance ou ajout de fonctionnalités prévu. Les sources publiques sont sélectionnées sans historique de développement ni captures matérielles privées.
