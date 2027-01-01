![Icône d’Apus](../../icons/apus-128.png)

# Apus

[English](../../README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · **Français** · [Deutsch](README.de.md) · [Português (Brasil)](README.pt-BR.md) · [Русский](README.ru.md)

Apus est un prototype d’émulateur de terminal pour Linux écrit en Rust avec wgpu. Il nécessite un environnement graphique compatible Vulkan, Fontconfig (`libfontconfig.so.1`) et une police à chasse fixe. Noto Sans CJK est recommandée pour le chinois et Noto Color Emoji pour les émojis en couleur.

## Installation

Téléchargez le paquet de votre distribution sur [GitHub Releases](https://github.com/rownix101/Apus/releases/latest). Vérifiez l’architecture avec `uname -m`. Pour `x86_64`, choisissez `amd64` et pour `aarch64`, choisissez `arm64`. Exécutez la commande correspondante dans un répertoire qui ne contient que ce paquet.

| Système | Commande d’installation |
| --- | --- |
| Debian / Ubuntu | `sudo apt install ./apus_*.deb` |
| Fedora | `sudo dnf install ./apus-*.rpm` |
| Arch Linux / Arch Linux ARM | `sudo pacman -U ./apus-*.pkg.tar.zst` |

Pour vérifier le paquet, téléchargez `SHA256SUMS` de la même version et lancez `sha256sum --ignore-missing -c SHA256SUMS`. Après installation, lancez `apus` depuis le menu des applications ou la ligne de commande.

## Exécution depuis les sources

Utilisez une chaîne d’outils Rust stable compatible avec l’édition 2024.

```sh
cargo run --locked
# Ou indiquez un programme et ses arguments
cargo run --locked -- /bin/bash --noprofile --norc
```

Par défaut, Apus ouvre votre shell. Parcourez l’historique avec la molette ou Maj + Page précédente / Page suivante. La saisie ramène en bas. Apus gère la saisie clavier de base, la validation par IME, les couleurs ANSI et 24 bits, les caractères chinois de largeur double et la synchronisation de la taille de la fenêtre.

Agrandissez le texte avec `Ctrl++` ou `Ctrl+=`, réduisez-le avec `Ctrl+-` et rétablissez sa taille avec `Ctrl+0`. Vous pouvez aussi maintenir `Ctrl` pendant le défilement à la molette ou au pavé tactile. Le zoom de 60 % à 240 % s’applique aux onglets et volets de la fenêtre. La barre d’onglets, les titres des volets et le panneau de commandes gardent leur taille.

Sélectionnez le texte par glissement du bouton gauche, un mot par double clic ou une ligne logique entière par triple clic, retours automatiques compris. Continuez à glisser pour étendre la sélection par mots ou lignes. `Ctrl+Shift+C` copie dans le presse-papiers système et `Ctrl+Shift+V` colle dans le volet actif. Le mode de collage encadré envoie plusieurs lignes en une seule opération. Cliquez dans le terminal pour désélectionner. Si le programme capture la souris, maintenez `Shift` pendant le glissement, le double ou le triple clic. `Ctrl+C` reste transmis au programme.

Les liens HTTP et HTTPS sont soulignés d’une ligne ondulée au survol. Cliquez à gauche pour ouvrir le navigateur par défaut ou faites glisser pour sélectionner du texte. Maintenez `Shift` pour désactiver temporairement les liens. Les URL sur plusieurs lignes et les liens web OSC 8 sont pris en charge. Le paquet `xdg-utils` fournit la commande `xdg-open` nécessaire. Les applications qui capturent la souris traitent leurs propres clics.

Les nouvelles sessions définissent `TERM_PROGRAM=apus` et `TERM_PROGRAM_VERSION` pour que Fastfetch affiche la version compilée dans le champ Terminal.

Les interfaces texte avec souris activée, comme Neovim avec `:set mouse=a`, reçoivent les clics, les glissements et le défilement à la molette ou au pavé tactile. Un toucher simule un clic gauche et un balayage vertical à un doigt simule la molette. Maintenez Maj pour parcourir l’historique. Sans mode souris, l’écran normal fait défiler l’historique. Sur l’écran secondaire, le mode de défilement alternatif traduit le défilement en flèches haut et bas.

Par défaut, la molette et les changements de page utilisent une transition de 140 ms. Le défilement par pixels suit directement le doigt. Pendant 100 ms après la saisie, Retour arrière, Suppr, Entrée, Tab, une validation IME ou un collage, le curseur suit immédiatement l’écho. Les flèches rétablissent aussitôt l’animation. Le curseur accélère puis ralentit, parcourant environ 65 % d’une cellule dans les premières 30 ms d’un trajet de 60 ms. Les déplacements longs ou entre lignes durent au plus 110 ms. Répéter une flèche conserve la vitesse dans le même sens. Quand les flèches horizontales, Début, Fin ou les touches de page modifient le contenu, un fondu enchaîné de 120 ms relie les vues. Depuis l’historique, ces touches ramènent progressivement en bas et la saisie y revient immédiatement. Le rafraîchissement continu cesse à la fin des animations.

## Commandes du shell

Dans une session interactive Bash, Zsh ou fish lancée par Apus, tapez `apus` puis une espace et appuyez sur Tab pour compléter une sous-commande, un thème ou une direction de division. Par exemple, Tab complète `apus theme pa` en `apus theme paper`. Des scripts de session temporaires chargent la complétion sans modifier votre configuration.

| Commande | Fonction |
| --- | --- |
| `apus help` | Afficher l’aide et les raccourcis |
| `apus theme list` | Lister les thèmes intégrés et personnalisés |
| `apus theme paper` | Appliquer paper à toutes les fenêtres du processus et enregistrer ce choix |
| `apus split right` | Ouvrir un shell à côté du volet appelant, dans la direction `left`, `right`, `top` ou `bottom` |
| `apus tab new` | Ouvrir un onglet dans la fenêtre appelante |

`apus help` et `apus theme list` fonctionnent aussi depuis un terminal externe. Les autres sous-commandes communiquent avec le processus actuel par un socket Unix privé. Exécuter `apus` seul démarre une nouvelle instance. Pour lancer un programme homonyme d’une sous-commande, indiquez son chemin.

## Thèmes

![Panneau des thèmes d’Apus avec aperçu de midnight](../themes.png)

Appuyez sur `Ctrl+Shift+P` ou cliquez sur le nom du thème à droite de la barre d’onglets pour ouvrir le panneau de commandes. Utilisez `↑` / `↓` pour voir l’aperçu dans la fenêtre active. Appuyez sur `Enter` ou cliquez sur la ligne du thème pour l’appliquer à toutes les fenêtres du processus. `Esc` annule. La saisie dans le panneau ouvert ne parvient pas au shell.

- `theme list` affiche les thèmes et leurs échantillons de couleurs.
- `theme paper` active le thème clair. Vous pouvez aussi saisir `theme pa`, compléter avec `Tab` et valider avec `Enter`.
- `theme midnight` rétablit le bleu nuit par défaut. Les autres thèmes intégrés sont `iris` en violet, `pine` en vert foncé et `ember` en brun chaud.

Le thème détermine la barre d’onglets, les titres des volets, les couleurs par défaut du texte et du fond et les 16 premières couleurs ANSI. Les couleurs 16–255 et les couleurs 24 bits définies par les applications restent intactes.

### Configuration globale et rechargement à chaud

Apus surveille `~/.config/apus/config.toml` et `~/.config/apus/themes/`. Si `$XDG_CONFIG_HOME` est un chemin absolu, le répertoire de configuration est `$XDG_CONFIG_HOME/apus/`. Chaque enregistrement actualise toutes les fenêtres sans interrompre les shells et programmes en cours.

Au démarrage, Apus configure inotify avant de lire les réglages. Au repos et pendant le rafraîchissement, seuls les thèmes en mémoire sont utilisés. Un enregistrement ordinaire ne relit que les fichiers modifiés. Le remplacement d’un répertoire ou le débordement de la file d’événements déclenche une nouvelle analyse. Les listes et la complétion dans Apus interrogent le processus par un socket local. Les requêtes externes et `apus --check-config` lisent le disque.

[config.toml](../config.toml) accepte trois champs facultatifs. Placez le fichier [dusk.toml](../themes/dusk.toml) utilisé dans cet exemple dans le sous-répertoire voisin `themes/`.

```toml
# ~/.config/apus/config.toml
theme = "dusk"
show_tabs = false
language = "auto"
```

- `theme` choisit le thème de démarrage. Toute modification prend effet immédiatement. En son absence, le dernier thème enregistré par le panneau ou une commande est utilisé, à défaut `midnight`. Un changement manuel laisse le TOML intact.
- `language` règle la langue de l’interface, de l’aide, des erreurs et du résumé de vérification. L’enregistrement actualise l’affichage sans changer la langue du shell. Les valeurs disponibles sont les suivantes. `zh-CN` (chinois simplifié), `zh-TW` (chinois traditionnel), `en` (anglais), `ja` (japonais), `ko` (coréen), `es` (espagnol), `fr` (français), `de` (allemand), `pt-BR` (portugais du Brésil), `ru` (russe).
  - Par défaut, `auto` prend la première valeur non vide de `LC_ALL`, `LC_MESSAGES` et `LANG` dans cet ordre. Une langue système inconnue donne l’anglais. Un choix explicite non pris en charge entraîne une erreur de configuration.
  - Les variantes régionales comme `ja_JP.UTF-8` et `es-419` sont acceptées. `zh-TW`, `zh-HK` et `zh-MO` utilisent le chinois traditionnel. Les autres régions chinoises utilisent par défaut le chinois simplifié. Les indications explicites `zh-Hans` ou `zh-Hant` priment sur la région.
- `show_tabs` vaut `true` par défaut. Avec `false`, toute la ligne supérieure disparaît. Les titres des volets, les raccourcis des onglets et le panneau des thèmes via `Ctrl+Shift+P` restent accessibles.

### Fichiers de thème

Les [cinq thèmes intégrés](../../themes/) et les thèmes personnalisés partagent le même format TOML. Les premiers sont inclus dans l’exécutable à la compilation, sans installation supplémentaire. Pour les modifier, copiez-en un sous un autre nom dans votre répertoire de thèmes ou héritez de sa palette avec `base` et ne précisez que les changements.

Enregistrez chaque thème dans `themes/<name>.toml`. Son nom, insensible à la casse, comporte de 1 à 58 lettres ASCII, chiffres, tirets ou traits de soulignement. Les noms intégrés et `list` sont réservés. Utilisez `apus theme dusk` ou prévisualisez les couleurs avec `Ctrl+Shift+P` puis appliquez police, taille et animations avec `Enter`.

```toml
# ~/.config/apus/themes/dusk.toml
base = "iris"
font = "monospace"
cell_width = 11

[colors]
background = "#161421"
foreground = "#e9e4f6"
accent = "#eab0ca"

[motion]
enabled = true
cursor_ms = 50
cursor_max_ms = 100
scroll_ms = 100
return_ms = 160
page_ms = 90
tab_ms = 120
```

- `base` désigne le thème intégré de référence, par défaut `midnight`. Les couleurs omises en sont héritées. `[colors]` accepte aussi `bar`, `surface`, `muted` et un tableau `ansi` dans l’ordre des indices 0–15. Toutes les couleurs suivent le format `"#RRGGBB"`.
- `font` vaut `monospace` par défaut. Vous pouvez indiquer une famille à chasse fixe installée. Listez les familles avec `fc-list : family`. `cell_width` va de 6 à 24 pixels physiques, avec une valeur initiale de 10 et une hauteur proportionnelle. `Ctrl+0` rétablit la taille du thème.
- Les durées de `[motion]` sont en millisecondes. `enabled = false` coupe toutes les animations en conservant le défilement direct du pavé tactile. Les valeurs par défaut figurent ci-dessous.

| Champ | Par défaut | Effet |
| --- | ---: | --- |
| `cursor_ms` | 60 | Déplacement d’une cellule. La valeur 0 désactive l’animation du curseur |
| `cursor_max_ms` | 110 | Durée maximale des longs déplacements, au moins `cursor_ms` |
| `scroll_ms` | 140 | Molette et changement de page |
| `return_ms` | 180 | Retour au bas de l’historique |
| `page_ms` | 120 | Fondu entre pages pendant la navigation |
| `tab_ms` | 140 | Réorganisation des onglets et mouvement de l’indicateur actif |

### Vérifier la configuration

`apus --check-config` vérifie la configuration principale et tous les thèmes sans ouvrir de fenêtre. En cas d’échec, la commande affiche le chemin, le motif et, pour les erreurs d’analyse, le numéro de ligne, puis renvoie le code 1. Un bandeau apparaît en haut des fenêtres ouvertes. `Esc` le masque. Les fichiers invalides conservent les derniers réglages valides. Corrigez et enregistrez pour faire disparaître le bandeau.

## Onglets, volets et fenêtres

Cliquez sur `+` dans la barre ou appuyez sur `Ctrl+Shift+T` pour ouvrir un shell. Le programme indiqué au lancement s’exécute uniquement dans le premier onglet. `Ctrl+Tab` passe au suivant et `Ctrl+Shift+Tab` au précédent. De `Alt+1` à `Alt+9`, sélectionnez les onglets 1 à 9 depuis la gauche. Un numéro absent ne change rien. Cliquez dans un volet pour l’activer et appuyez sur `Ctrl+Shift+W` pour le fermer.

- **Faire défiler les onglets** Si la barre déborde, faites-la défiler horizontalement ou verticalement à la molette ou au pavé tactile. La session active ne change pas. Les raccourcis ramènent l’onglet sélectionné dans la zone visible.
- **Redimensionner** Faites glisser le séparateur vertical entre volets voisins ou horizontal entre volets superposés. Les divisions imbriquées se règlent séparément et gardent leurs proportions au redimensionnement de la fenêtre.
- **Agrandir temporairement** `Ctrl+Shift+Z` étend le volet actif à tout l’onglet. Répétez pour rétablir la disposition. Les autres sessions continuent. Chaque onglet mémorise son état. Ajouter ou retirer un volet rétablit les divisions.
- **Fermer une fenêtre** Le bouton de fermeture ou `Alt+F4` vérifie tous les onglets et volets. Si un programme tourne au premier plan, si des tâches restent en arrière-plan ou si le repos du shell est incertain, une confirmation apparaît avec Annuler sélectionné. `Esc` permet de revenir, `Tab` sélectionne Fermer et `Enter` confirme. La fermeture individuelle des onglets et volets reste inchangée.
- **Fermer un onglet** Cliquez sur `×` à droite pour terminer tous ses terminaux, divisions comprises. Fermer un onglet en arrière-plan conserve l’onglet actif. Fermer le dernier ferme la fenêtre.
- **Diviser** Faites glisser un autre onglet dans le terminal et lâchez-le près de l’un des quatre bords. Une zone translucide de la couleur d’accent prévisualise la division et un cadre délimite le nouveau volet ou groupe. Déposez d’autres onglets sur les volets pour imbriquer les divisions.
- **Restaurer et réordonner** Ramenez le titre d’un volet dans la barre pour en faire un onglet indépendant. Faites glisser les onglets le long de la barre pour les réorganiser. `Esc` annule le déplacement.
- **Détacher et fusionner** Hors de la barre, déplacez le pointeur dans la fenêtre pour prévisualiser une division. En sortant un onglet ou un titre de volet, une fenêtre indépendante suit le pointeur. Relâchez pour la garder. Dans une autre fenêtre du processus, déposez sur la barre pour ajouter un onglet ou dans le contenu pour le diviser. Un onglet emporte tout le groupe, un titre seulement son terminal. Le déplacement du dernier onglet ferme la fenêtre vide.

Le déplacement préserve le PTY, les processus enfants et l’historique. Fermer une fenêtre termine tous ses terminaux. Wayland natif est privilégié. X11 utilise les coordonnées globales. `APUS_BACKEND=x11` impose X11 ou XWayland.

Sous Wayland, le déplacement entre fenêtres utilise les coordonnées locales du compositeur. Le suivi en temps réel exige `xdg_toplevel_drag_v1`. Sans cette extension, le dépôt reste possible dans les autres fenêtres du processus, mais le compositeur peut annuler un dépôt sur le bureau. `Ctrl+Shift+M` déplace le volet actif vers la barre de la dernière autre fenêtre Apus utilisée.

## Flux de données

1. `main.rs` collecte les événements de fenêtre avec winit. alacritty_terminal traite la sortie dans l’ordre sur le fil du PTY. Les demandes de rafraîchissement en double d’une image sont regroupées et les réponses du protocole transmises directement.
2. `screen.rs` compare caractères, couleurs et styles dans les zones signalées par le terminal, puis libère le verrou. Le défilement fait tourner la grille circulaire et vérifie le contenu pour réutiliser les lignes intactes. L’animation du curseur marque uniquement ses deux positions.
3. `font.rs` partage les polices analysées. Jusqu’à 4 fils Rayon développent en parallèle les contours des grands lots de nouveaux glyphes. Les emplacements de l’atlas suivent l’ordre d’apparition. Les glyphes absents du cache sont transférés par lots.
4. La barre et les volets partagent dans une fenêtre le pipeline de calcul de rastérisation des glyphes, avec des atlas séparés. `raster.wgsl` sélectionne les arêtes qui croisent chaque ligne de balayage et calcule le remplissage selon la règle de l’indice non nul par échantillonnage 4×4 de sous-pixels. La couverture réside dans un tampon de stockage GPU dont l’emplacement 0 reste vide. À la taille par défaut, l’atlas passe de 128 à 8192 emplacements de 20×22, à 1 octet par pixel, soit environ 3.44 MiB au maximum. Les images couleur sont allouées séparément.
5. `screen.rs` compare les répétitions par groupes de 8 cellules sur x86-64 avec AVX2 ou ARM64 avec NEON et ne compacte qu’une fois les groupes voisins identiques. Un cache de glyphes à correspondance directe de 512 entrées évite la table de hachage en cas de succès. En dessous de 32 cellules ou sur CPU incompatible, le traitement est scalaire. `gpu.rs` fusionne les mises à jour voisines. Une cellule GPU de 8 octets contient l’identifiant du glyphe, deux couleurs 24 bits et les bits de style. `scatter.wgsl` écrit en parallèle plusieurs correctifs dispersés d’un même transfert.
6. `display.wgsl` redessine les zones modifiées dans une texture persistante et le GPU copie les lignes visibles vers l’image de la fenêtre. Les changements complets et les fondus dessinent directement l’image entière. L’affichage normal ne nécessite aucune relecture de la mémoire GPU.

## Pipeline asynchrone CPU et GPU

Avec le réglage par défaut `APUS_PIPELINE=auto`, un fil dédié assure la soumission et la présentation dès qu’un volet transfère au moins 128 octets de grille ou ajoute au moins 16 glyphes. Le fil principal peut traiter les événements, capturer l’image suivante et préparer les glyphes. Il soumet directement les petits changements. `APUS_PIPELINE=0` désactive le fil et `APUS_PIPELINE=1` l’impose à chaque image. Si sa création échoue, le mode direct prend le relais.

Chaque fenêtre attend au plus une image pour les appels de soumission et de présentation du fil. La soumission précédente est récupérée avant d’écrire les tampons suivants, de reconfigurer la chaîne de présentation ou de fermer la fenêtre. Le rendu normal n’attend pas que le GPU soit inactif.

## Réutilisation des tampons de transfert GPU

Par défaut, `APUS_UPLOAD=ring` alloue à la demande 3 emplacements intermédiaires par moteur de rendu, de 2 MiB chacun au maximum. Grille, correctifs dispersés, tâches de glyphes et contours partagent celui de l’image. La réutilisation exige la fin de lecture du GPU et un remappage réussi. Si les emplacements sont occupés ou trop petits, le transfert passe directement par la file. Les tampons de destination et groupes de liaison des tâches et contours sont réutilisés. L’espace des contours grandit au besoin.

`APUS_UPLOAD=reuse` ne réutilise que les tampons de destination et groupes de liaison des glyphes. `APUS_UPLOAD=legacy` rétablit le chemin initial. Les trois modes acceptent `APUS_PIPELINE`. Dans `APUS_STATS=1`, `staged_bytes` inclut les octets de remplissage d’alignement intermédiaire.

## Tampon d’historique

Chaque terminal conserve 10 000 lignes par défaut. Le défilement réserve généralement les indices par lots de 1 000 et alloue les cellules à la demande. Un fil de fond partagé démarre au besoin pour préparer des lignes vides. Chaque lecteur possède une file circulaire à producteur et consommateur uniques, visant 96 KiB pour 2 à 48 lignes. Le réapprovisionnement suit la consommation. Une fois la file épuisée puis remplie, le fil surveille la demande pendant 32 microsecondes pour réduire l’attente lors des rafales. Après environ 4 ms à pleine capacité, il attend le prochain retrait. Si aucune ligne n’est prête, le fil courant en alloue une. L’historique plein réutilise les lignes en boucle.

## Performances

### Mesures d’Apus et kitty

| Test | Apus | kitty |
| --- | ---: | ---: |
| Démarrage jusqu’au premier envoi de contenu de la fenêtre principale | 72.70 ms | 136.74 ms |
| XWayland, touche jusqu’au changement du fond (P50 / P95) | 0.78 / 1.05 ms | 0.75 / 1.12 ms |
| Lignes vides, aller-retour PTY par ligne défilée | 17.3 µs | 711.8 µs |
| Texte court, aller-retour PTY par ligne défilée | 17.3 µs | 1,106.9 µs |
| Défilement groupé de 50 000 lignes vides, historique plein | 1.31 ms | 15.53 ms |
| Défilement groupé de 50 000 lignes courtes, historique plein | 4.71 ms | 15.99 ms |
| PSS du terminal (avant le texte court / après 10 000 lignes) | 26.1 / 49.9 MiB | 70.9 / 102.5 MiB |

| Débit PTY (MiB/s, plus élevé est préférable) | Apus | kitty |
| --- | ---: | ---: |
| ASCII | 278.3 | 232.8 |
| Journaux chinois et anglais | 211.3 | 139.1 |
| Séquences de contrôle CSI | 148.7 | 83.2 |
| Chinois continu avec retour automatique | 228.6 | 146.4 |
| Plusieurs langues mélangées | 217.8 | 142.3 |
| Émojis composés | 139.7 | 102.3 |

[Environnement, méthode et commandes de reproduction](../benchmarks.md)

## Vérification

```sh
cargo test --locked
# Inclut la relecture Vulkan et l’édition interactive. Nécessite des polices chinoises et latines, Noto Color Emoji, Bash, Zsh et fish 4.x
cargo test --locked -- --include-ignored
cargo clippy --locked --all-targets --all-features -- -D warnings
```

## Texte, saisie et récupération

- Les cellules mesurent par défaut 10×22 pixels physiques. Les caractères combinés sont normalisés en NFC puis Rustybuzz positionne les marques restantes dans la cellule. Le gras utilise les glyphes gras de Fontconfig ou à défaut les glyphes ordinaires.
- `vendor/alacritty_terminal` repose sur la version 0.26.0. Le terminal range les points de code suivants d’un émoji dans sa première cellule et préserve la séquence à la copie. Familles courantes, professions, teintes de peau, drapeaux, touches et cœurs rouges avec VS16 occupent chacun deux colonnes. Par exemple, `A👨‍👩‍👧‍👦B` en occupe quatre. Préservez cette modification et refaites les tests en mettant la dépendance à jour.
- Pour Bash, Zsh et fish, Apus charge des scripts temporaires de session via `PROMPT_COMMAND`, `ZDOTDIR` et `XDG_DATA_DIRS` sans modifier la configuration personnelle. Retour arrière et Suppr effacent par défaut les émojis entiers, y compris avec les raccourcis autopair standard de fish. Pour le texte non ASCII, Bash et Zsh appellent l’exécutable Apus courant par un tube afin de calculer les limites de graphèmes. Zsh active `COMBINING_CHARS`. Bash désactive `bind-tty-special-chars` de Readline pour le retour arrière par défaut afin d’éviter une réinitialisation à chaque invite. Il désactive aussi la surbrillance de la région active (`enable-active-region`) pour éviter les décalages passagers du surlignage lors des collages rapides. Le collage encadré reste actif.
- Sur l’écran normal en mode collage encadré, Apus identifie le shell via le groupe de processus au premier plan et adapte le curseur à son calcul des largeurs. L’édition préserve les lignes logiques. L’affichage et la copie recomposent les séquences coupées selon la largeur et placent le curseur après le caractère combiné. Un fish imbriqué peut charger les raccourcis de suppression. Des raccourcis personnalisés, des variables redéfinies, des scripts ignorés ou un environnement vidé peuvent interrompre l’intégration. Le curseur de l’écran secondaire reste inchangé.
- Les modificateurs xterm usuels sont pris en charge pour F1–F12, flèches, Début, Fin, Insertion, Suppr et touches de page. Les raccourcis Apus sont prioritaires.
- En cas de perte inattendue du périphérique ou de la surface de rendu, la fenêtre tente de reconstruire les ressources GPU en conservant PTY, processus enfants et historique. Si l’initialisation échoue, elle réessaie après un délai.

## Limites actuelles

- L’affichage retient au plus les 32 premiers points de code supplémentaires par cellule. Chaque processus enregistre 16384 combinaisons distinctes, puis ne garde que le premier point des nouvelles. La mise en forme complexe entre cellules manque encore. Les émojis dépendent des images PNG de la police et peuvent être monochromes. À défaut, le rendu utilise contours, caractères de base ou symboles de remplacement. Les shells et interfaces qui calculent leurs propres largeurs peuvent se désynchroniser. Si une commande dépasse la partie visible de l’éditeur, seul le texte renvoyé par le shell peut être recomposé. L’historique garde la disposition initiale.
- Chaque moteur de rendu met en cache 8191 glyphes non vides, gras et ordinaires comptés séparément. Si la capacité ou le tampon de contours par lot du périphérique est insuffisant, les glyphes non alloués apparaissent sous forme de carrés vides.
- Le protocole clavier Kitty est partiellement pris en charge. La récupération GPU a été testée par des notifications simulées. Les réinitialisations réelles du pilote restent à vérifier. Les mesures de saisie se limitent à X11 / XWayland et ne couvrent pas le délai physique total entre la touche et la lumière de l’écran.

## Publication

GitHub Actions compile, teste et produit les paquets sur des exécuteurs natifs x86_64 et ARM64 sous Ubuntu 26.04. Les artefacts sont disponibles dans le workflow après un envoi sur main, une demande de fusion ou un lancement manuel. Une étiquette correspondant à Cargo.toml, par exemple `v0.2.0`, ne publie une version GitHub Release qu’après réussite des deux architectures.

Le développement et les tests utilisent Rust stable. Le profil `dist` privilégie la vitesse pour Apus, alacritty_terminal et vte et la taille pour les autres dépendances et la bibliothèque standard. Il active le LTO complet, supprime les symboles et les traces de la bibliothèque standard et interrompt le processus en cas de panic. Avec glibc 2.36 ou plus récente, le script compresse aussi les relocalisations relatives avec RELR. Ces paquets nécessitent un chargeur dynamique compatible. Pour analyser un plantage, utilisez une compilation de développement.

La création locale des paquets nécessite Python 3.11+ et nFPM 2.49.2. Les commandes suivantes écrivent les paquets de l’architecture courante dans `dist/`.

```sh
rustup toolchain install nightly-2026-12-26 --profile minimal --component rust-src
packaging/build.sh
```

## Licence

Apus est distribué sous la [Licence publique générale GNU version 3](../../LICENSE) uniquement (`GPL-3.0-only`). Les composants tiers de `vendor/` conservent leurs licences respectives.
