<img width="1920" height="1080" alt="Capture d’écran du 2026-12-05 10-22-21" src="https://github.com/user-attachments/assets/326aba64-3e0f-405e-a367-d5a3a89edae1" />
<img width="1920" height="1080" alt="Capture d’écran du 2026-12-05 10-16-16" src="https://github.com/user-attachments/assets/c6d64a6d-4f59-4fba-9464-c2296d15088e" />
<img width="1920" height="1080" alt="Capture d’écran du 2026-12-05 10-16-29" src="https://github.com/user-attachments/assets/27266fac-a55f-4283-84d1-e43eff81020f" />
<img width="1920" height="1080" alt="Capture d’écran du 2026-12-05 10-16-53" src="https://github.com/user-attachments/assets/77732b8b-2da5-4b5b-8bfa-036c8b83a6dc" />
<img width="1920" height="1080" alt="Capture d’écran du 2026-12-05 10-17-05" src="https://github.com/user-attachments/assets/6837e961-ee47-4393-aaa0-92947fb34740" />


# GameShift

**Surveillance matérielle, benchmarks, statistiques de jeu et profils GPU sous Linux.**

GameShift rassemble le suivi du CPU et des GPU dans une interface GTK4.
Son moteur de benchmark, **Aurelia**, permet de mesurer les performances et de
comparer les résultats. Des profils permettent également de gérer les réglages
pris en charge par les cartes AMD Radeon.

Version actuelle : **0.5.0-alpha.7**, édition du 20 décembre 2026, expérimentale.
Elle est distribuée en paquet Debian 13. L’AppImage reste en 0.5.0-alpha.5.

## Fonctionnalités

- **Monitoring CPU/GPU** : fréquences, températures, utilisation et mémoire,
  selon les capteurs accessibles.
- **Processus GPU** : affichage des applications utilisant la carte et suivi
  des compteurs exposés par le pilote.
- **Aurelia** : benchmarks CPU, système et scène Vulkan, avec historique et
  comparaison des résultats à protocole identique.
- **Statistiques de jeu** : FPS, 1 % et 0,1 % low et temps d’image des jeux
  Vulkan 64 bits (natifs, DXVK, VKD3D-Proton), en direct pendant la partie puis
  dans l’historique de l’onglet Jeux. Layer Vulkan facultatif, sans modification
  du rendu, activé depuis les Réglages sans droits administrateur.
- **Ventilation GPU** : cinq modes en clair (Automatique, Silencieux, Équilibré,
  Frais, Vitesse fixe) depuis l'accueil, courbe personnalisée dans Performances.
  Cartes RX 6000 et antérieures pilotées par `pwm1`.
- **Profils Radeon** : enregistrement des réglages, association à des applications
  et sélection depuis l’icône de notification.
- **Quitter GameShift** : fermeture de la fenêtre et arrêt de l’agent depuis
  l’icône de notification, avec conservation des profils enregistrés.

Les mesures restent locales. Aucun compte ni envoi automatique de données.

## Téléchargement et lancement

### Debian 13 (0.5.0-alpha.7)

Télécharger le [paquet amd64 et son SHA-256](https://github.com/getsugah/gameshift/releases/tag/v0.5.0-alpha.7-2-20261220), puis
exécuter ces commandes dans le dossier de téléchargement :

```sh
sha256sum -c gameshift_0.5.0-alpha.7-2_amd64.deb.sha256
sudo apt install ./gameshift_0.5.0-alpha.7-2_amd64.deb
```

### AppImage (0.5.0-alpha.5)

Télécharger l’[AppImage x86_64 et son SHA-256](https://github.com/getsugah/gameshift/releases/tag/v0.5.0-alpha.5-20261208), puis
exécuter ces commandes dans le dossier de téléchargement :

```sh
sha256sum -c GameShift-0.5.0-alpha.5-20261208-x86_64.AppImage.sha256
chmod +x GameShift-0.5.0-alpha.5-20261208-x86_64.AppImage
./GameShift-0.5.0-alpha.5-20261208-x86_64.AppImage
```

L’AppImage nécessite **glibc ≥ 2.41**, des pilotes graphiques fonctionnels et
**Vulkan** pour le benchmark GPU. L’application se lance avec un compte utilisateur
habituel, sans `sudo`.

Le monitoring et les benchmarks fonctionnent sans le composant de contrôle Radeon.
Les réglages AMD nécessitent son activation depuis l’application. La puissance CPU
aussi, lorsque le système réserve ce compteur à l’administrateur. Si une version
précédente est déjà installée, **Mettre à jour les contrôles GPU** permet d’obtenir
l’agent de cette version.

## État de l’alpha

Les capteurs et réglages disponibles dépendent du matériel et du pilote. La prise
en charge des différentes cartes reste à valider sur matériel réel. Le suivi des
processus avec le pilote propriétaire NVIDIA n’est pas implémenté.

Les détails techniques figurent dans le [guide de l’alpha](docs/ALPHA.md).

## Sources et licence

GameShift est un projet personnel distribué tel quel, **sans garantie**.
**Aucun support, aucune maintenance ni ajout de fonctionnalités n’est prévu.**
Les demandes d’aide, de correction ou d’évolution et les contributions externes
ne sont pas prises en charge.

Les sources sont disponibles sous **GPL-3.0-or-later**. Elles peuvent être étudiées,
modifiées et redistribuées dans le respect de [LICENSE](LICENSE) et des mentions
des auteurs. Les composants tiers conservent [leurs propres licences](docs/THIRD_PARTY.md).

Le projet utilise Rust, GTK4/libadwaita et Vulkan. Les instructions de compilation
se trouvent dans le [guide de compilation](docs/PUBLIC_BUILD.md).
