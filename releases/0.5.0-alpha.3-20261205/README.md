# GameShift 0.5.0-alpha.3-20261205

GameShift 0.5.0-alpha.3 — édition du 5 décembre 2026.

Cette préversion ajoute les **statistiques de jeu** : un layer Vulkan facultatif mesure les FPS, les 1 % et 0,1 % low et le temps d’image des jeux Vulkan 64 bits (natifs, DXVK, VKD3D-Proton), sans modifier le rendu. Les parties s’affichent en direct dans le nouvel onglet Jeux et sur la carte « Dernier jeu » de l’accueil, puis restent dans l’historique au-delà d’une minute. Le layer s’installe dans le dossier utilisateur, sans droits administrateur, depuis Réglages → Statistiques de jeu.

Elle reprend aussi l’interface d’après les maquettes : en-tête unique, accueil en cartes avec préréglages Silence, Équilibré, Gaming et Performance, carte Moteurs GPU en pourcentage, barème d’affichage des benchmarks et détails du stockage (interface du disque, température pendant le test).

### Téléchargement

- `GameShift-0.5.0-alpha.3-20261205-x86_64.AppImage` et son SHA-256.
- Archive des sources de cette édition et son SHA-256.
- Inventaire des composants natifs et rapport de validation.

La version interne passe à 0.5.0-alpha.3 : si les contrôles GPU sont déjà installés, **Mettre à jour les contrôles GPU** installe l’agent correspondant. Les anciennes publications sont conservées.

Base Debian 13 x86_64, glibc ≥ 2.41 ; pilotes graphiques et Vulkan fournis par l’hôte. Lancer sans sudo. Les profils de réglage Radeon et les statistiques de jeu restent facultatifs.

Construction publique avec remappage des chemins locaux. 216 tests logiciels réussis ; 8 tests opt-in ignorés. Empreintes, notices, bibliothèques natives, base glibc et cinq commandes en lecture seule vérifiées. Aucune validation graphique ou matérielle étendue n’est revendiquée.

Logiciel expérimental fourni sans garantie, sous GPL-3.0-or-later ; composants tiers sous leurs licences respectives. Aucun support, maintenance ou ajout de fonctionnalités prévu. Les sources publiques sont sélectionnées sans historique de développement ni captures matérielles privées.
