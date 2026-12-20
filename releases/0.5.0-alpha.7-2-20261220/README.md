# GameShift 0.5.0-alpha.7-2-20261220

GameShift 0.5.0-alpha.7 — édition du 20 décembre 2026, paquet Debian 13.

- **Paquet Debian 13** : GameShift s'installe avec `apt` et utilise GTK4, libadwaita et Vulkan du système. « Activer les contrôles GPU » ne fait plus qu'autoriser le compte.
- **OverDrive** (RX 7000 et plus récentes) : GameShift indique s'il est désactivé et peut l'activer après confirmation et autorisation Polkit. L'effet arrive au redémarrage et l'activation peut être annulée.
- **RX 7000 et plus récentes sans OverDrive** : le pilotage direct `pwm1`, refusé par le noyau, n'est plus proposé.
- **Puissance CPU** : quand le système réserve le compteur à l'administrateur, l'accueil propose « Configurer l'accès à la puissance CPU ». Ce bouton ouvre Profils, où « Activer les contrôles GPU » autorise le service qui lit aussi ce compteur.

### Téléchargement

- `gameshift_0.5.0-alpha.7-2_amd64.deb` et son SHA-256. Installation : `sudo apt install ./gameshift_0.5.0-alpha.7-2_amd64.deb`.
- Archive des sources de cette édition et son SHA-256.
- Rapport de validation.

Pas d'AppImage pour cette édition : la dernière reste celle de la 0.5.0-alpha.5. Les anciennes publications sont conservées.

Construction publique avec remappage des chemins locaux. 226 tests logiciels réussis ; 13 tests opt-in ignorés. Installation et mise à jour vérifiées dans une machine virtuelle Debian 13, affichage du bouton vérifié sur un Ryzen 9 3900. L'activation du service depuis ce bouton et l'activation de l'OverDrive n'ont pas été revérifiées pour cette édition. Aucune validation matérielle étendue n'est revendiquée.

Logiciel expérimental fourni sans garantie, sous GPL-3.0-or-later ; composants tiers sous leurs licences respectives. Aucun support, maintenance ou ajout de fonctionnalités prévu. Les sources publiques sont sélectionnées sans historique de développement ni captures matérielles privées.
