# TaskbarPop

[English](../../README.md) · [繁體中文](README.zh-Hant.md) · [简体中文](README.zh-Hans.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · **Français** · [Deutsch](README.de.md)

Gardez une douzaine d’applications à portée de main sans encombrer la barre des tâches. TaskbarPop les réunit dans quelques icônes de groupe : cliquez sur l’une d’elles et ses applications apparaissent au-dessus, prêtes à être ouvertes, affichées ou à recevoir un fichier.

<img src="../images/demo.gif" width="720" alt="Ouvrir un groupe, ajouter un fichier depuis le Bureau, réorganiser les icônes, ouvrir un fichier avec une application, basculer vers une fenêtre ouverte et la grille">

*Dans l’ordre : ouvrir un groupe, faire glisser un fichier depuis le Bureau, réorganiser par glissement, déposer un fichier sur une application pour l’ouvrir, basculer vers une fenêtre déjà ouverte, et la grille. Le Bureau est une illustration ; les groupes sont dessinés par TaskbarPop lui-même.*

<img src="../images/before-after.png" width="732" alt="Avant et après : douze icônes d’applications dans la barre des tâches, puis les mêmes applications en trois groupes">

*En haut : 12 applications, 12 icônes. En bas : les mêmes 12 applications en trois groupes, dont un ouvert.*

- **Moins d’encombrement.** Une seule icône réunit jusqu’à 12 applications, fichiers, dossiers ou sites web.
- **Glisser-déposer.** Faites glisser des fichiers depuis le Bureau, déplacez les icônes pour les réorganiser ou déposez un fichier sur une application pour l’ouvrir.
- **Rapide à configurer.** Au premier lancement, TaskbarPop repère les applications courantes de votre PC et propose des groupes.
- **Retour à vos fenêtres.** Les applications déjà ouvertes ont un petit point en dessous. Cliquez sur l’une d’elles pour revenir à sa fenêtre.
- **À votre goût.** Deux dispositions, trois styles, trois animations et un thème clair ou sombre.
- **9 langues.** TaskbarPop suit la langue d’affichage de Windows, ou celle que vous choisissez.

<img src="../images/styles.png" width="732" alt="Les trois styles : Cercles, Fond partagé et Icônes seules">

*Styles, de gauche à droite : Cercles, Fond partagé, Icônes seules.*

## Installation

Il vous faut Windows 11 ou Windows 10 (22H2) en version 64 bits, avec la barre des tâches en bas de l’écran. Ni droits d’administrateur ni autre logiciel ne sont nécessaires.

1. Téléchargez `TaskbarPop-Setup-x.y.z.exe` depuis la [dernière version](../../../../releases/latest) et lancez-le.
2. Le programme d’installation n’est pas signé : Windows peut afficher « Windows a protégé votre ordinateur ». Si vous faites confiance à la source du fichier, choisissez « Informations complémentaires », puis « Exécuter quand même ».
3. La dernière page propose deux options : « Créer une icône sur le Bureau » et « Exécuter TaskbarPop ». Décochez celles dont vous ne voulez pas.

À la première ouverture, TaskbarPop vous guide en trois étapes :

1. **Choisissez des applications pour vos groupes.** Chaque catégorie cochée devient un groupe. Vous pourrez tout modifier plus tard.
2. **Placez vos groupes dans la barre des tâches.** Choisissez « Placer dans la barre des tâches » pour chaque groupe, puis « Oui » si Windows le demande.
3. **Démarrer avec Windows.** Activez cette option pour que le premier clic après le démarrage soit rapide.

Vous pouvez passer les deux dernières et y revenir plus tard dans la fenêtre des paramètres.

TaskbarPop reste actif en arrière-plan et affiche une icône bleue à trois points blancs à l’extrémité droite de la barre des tâches. Windows peut la masquer sous « ^ ». Faites-la glisser à l’extérieur pour la voir en permanence.

## Mises à jour

TaskbarPop se connecte à GitHub une fois par jour pour rechercher une nouvelle version. Il la télécharge, puis l’installe quand vous n’avez pas utilisé le PC depuis 5 minutes et qu’aucune application n’est en plein écran. Vos groupes, vos paramètres et les icônes épinglées sont conservés. Sur une connexion limitée, il ne recherche et ne télécharge rien de lui-même.

- **Pour désactiver cette option :** ouvrez la fenêtre des paramètres, choisissez « À propos » et désactivez « Mettre à jour automatiquement ». TaskbarPop ne recherche alors plus les mises à jour de lui-même. Pour savoir à quoi il se connecte, consultez [Confidentialité et connexions](#confidentialité-et-connexions).
- **Pour mettre à jour tout de suite :** choisissez « Rechercher les mises à jour » sur la même page, puis « Mettre à jour ». Cela fonctionne aussi quand les mises à jour automatiques sont désactivées.
- **Pour mettre à jour à la main :** téléchargez le programme d’installation depuis la [dernière version](../../../../releases/latest) et lancez-le. Faites-le une fois si vous avez la version 1.0.0, qui ne se met pas à jour toute seule. Cela répare aussi TaskbarPop après une coupure de courant pendant une mise à jour.

## Placer un groupe dans la barre des tâches

Ouvrez TaskbarPop depuis le menu Démarrer, sélectionnez un groupe et cochez « Afficher dans la barre des tâches ». Choisissez « Oui » si Windows le demande. Faites-le une fois par groupe.

- **Windows ne demande rien :** Windows 10 ne le fait jamais. Sous Windows 11, vérifiez que les notifications de Windows sont activées. Si vous avez déjà choisi « Non », il faudra peut-être redémarrer le PC.
- **Pour retirer un groupe de la barre des tâches :** faites un clic droit sur son icône et désépinglez-la. Sous Windows 10, vous pouvez aussi décocher la case. Windows 11 ne permet pas aux programmes de désépingler les icônes : y décocher la case n’a donc aucun effet.
- **Raccourcis du menu Démarrer :** les groupes épinglés apparaissent aussi dans le dossier `TaskbarPop` du menu Démarrer. Windows a besoin de ces raccourcis, ne les supprimez pas.
- **La case « Afficher dans la barre des tâches » n’apparaît pas :** votre version de Windows ne la prend pas en charge. Ouvrez `%USERPROFILE%\.taskbarpop\shortcuts`, faites Maj + clic droit sur le raccourci du groupe et choisissez « Épingler à la barre des tâches ».

## Utilisation

| Pour | Faites ceci |
|---|---|
| Ouvrir ou fermer un groupe | Cliquez sur son icône. Échap ou un clic ailleurs le ferme aussi. |
| Ouvrir un groupe au clavier | Appuyez sur le raccourci clavier du groupe, par exemple Ctrl+Alt+1. La première application est déjà sélectionnée : vous pouvez utiliser tout de suite les flèches gauche et droite et Entrée. Appuyez de nouveau sur le raccourci pour fermer le groupe. Le raccourci se définit dans la page « Groupes » des paramètres. |
| Ouvrir une application | Cliquez dessus, ou sélectionnez-la avec les flèches gauche et droite, puis appuyez sur Entrée. Dans la grille, les flèches haut et bas changent de ligne. Si elle est déjà ouverte, sa fenêtre s’affiche. |
| Ouvrir une application avec une seule touche | Dans un groupe ouvert, appuyez sur 1 à 9 pour les neuf premières applications, ou sur 0 pour la dixième. Le pavé numérique fonctionne aussi. Avec la touche Maj enfoncée, l’application est relancée même si elle est déjà ouverte. |
| Ouvrir tout un groupe | Appuyez sur Ctrl+Entrée dans le groupe ouvert, ou faites un clic droit sur une application et choisissez « Tout ouvrir ». Les applications qui ont déjà une fenêtre ouverte sont ignorées. Les fichiers, les dossiers et les sites web s’ouvrent toujours. |
| Relancer une application ouverte | Faites un clic droit dessus et choisissez « Ouvrir une nouvelle fenêtre ». Vous pouvez aussi cliquer dessus en maintenant la touche Maj enfoncée, ou avec le bouton central de la souris. |
| Choisir une fenêtre d’une application | Faites un clic droit dessus et choisissez la fenêtre en haut du menu. Les fenêtres y figurent quand l’application en a deux ou plus, jusqu’à 9, en commençant par la dernière utilisée. |
| Exécuter une application en tant qu’administrateur | Faites un clic droit dessus et choisissez « Exécuter en tant qu’administrateur ». Pour le faire à chaque fois, choisissez « Toujours exécuter en tant qu’administrateur » ou cliquez sur le bouclier à côté de l’application dans les paramètres. Windows peut encore vous demander de confirmer. Seules les applications compatibles proposent ces options. |
| Ajouter un élément à un groupe | Ouvrez le groupe, puis faites glisser des fichiers, dossiers ou raccourcis du Bureau ou de l’Explorateur de fichiers vers un espace vide du groupe. Vos fichiers restent à leur place. |
| Ouvrir un fichier avec une application | Ouvrez le groupe, puis faites glisser le fichier du Bureau ou de l’Explorateur de fichiers sur l’application. Les raccourcis, programmes et dossiers sont ajoutés au groupe. |
| Réorganiser les applications | Faites glisser une icône vers sa nouvelle place dans le groupe ouvert. |
| Déplacer une application vers un autre groupe | Faites glisser son icône sur celle de l’autre groupe dans la barre des tâches. Ce groupe doit y être épinglé et visible. |
| Changer la disposition | Ouvrez les paramètres, choisissez « Apparence », puis « Arc » ou « Grille » sous « Disposition ». Ce choix s’applique à tous les groupes. |
| Changer de style | Faites un clic droit sur une application d’un groupe ouvert et choisissez « Cercles », « Fond partagé » ou « Icônes seules ». |
| Ouvrir les paramètres | Cliquez sur l’icône TaskbarPop à l’extrémité droite de la barre des tâches, ou ouvrez TaskbarPop depuis le menu Démarrer. |
| Quitter | Faites un clic droit sur l’icône TaskbarPop à l’extrémité droite de la barre des tâches et choisissez « Quitter ». Un clic sur un groupe le relance. |

Pendant le glissement, un texte à côté du pointeur indique ce qui se passera au relâchement. Rien ne change avant. Pour annuler, appuyez sur Échap ou relâchez ailleurs.

Un petit point sous une application indique qu’elle a une fenêtre ouverte. Si elle en a plusieurs, vous revenez à la dernière utilisée, et cliquer de nouveau fait défiler les autres à tour de rôle. Avec deux fenêtres, il y a deux points, et avec trois ou plus, trois. Une application qui n’a qu’une icône à l’extrémité droite de la barre des tâches, sans fenêtre, n’a pas de point. Cliquer dessus la lance comme d’habitude.

Les raccourcis clavier ne fonctionnent que lorsque TaskbarPop est en cours d’exécution : il est donc conseillé d’activer « Démarrer avec Windows ». Un groupe qui n’est pas dans la barre des tâches s’ouvre en bas, au centre de l’écran où se trouve le pointeur de la souris. Sur les claviers dotés d’une touche AltGr, AltGr équivaut à Ctrl+Alt : un raccourci comme Ctrl+Alt+Q peut donc vous empêcher de saisir le caractère obtenu avec AltGr+Q.

## Paramètres

<img src="../images/settings.png" width="700" alt="La page « Groupes » de la fenêtre des paramètres">

Les modifications sont enregistrées automatiquement et s’appliquent à la prochaine ouverture d’un groupe.

- **Groupes :** ajoutez, renommez et supprimez des groupes. Ajoutez, retirez et réorganisez les applications. Vous pouvez aussi faire glisser des fichiers et des raccourcis dans un groupe. Cliquez sur l’icône d’un groupe ou d’une application pour utiliser votre propre image : PNG, JPG, BMP, ICO, ou l’icône d’un programme ou d’un raccourci. Choisissez « Ajouter un site web… » pour ajouter un site web : le nom et l’icône sont facultatifs et, sans icône, TaskbarPop essaie d’utiliser celle du site. Les éléments introuvables sont signalés, et « Localiser… » permet d’indiquer leur nouvel emplacement. Pour attribuer un raccourci clavier à un groupe, cliquez sur le petit bouton « Raccourci clavier » sous le nom du groupe. Dans la fenêtre qui s’ouvre, cliquez sur le champ et appuyez sur les touches voulues, par exemple Ctrl+Alt+1. Le raccourci est enregistré aussitôt ; appuyez sur Échap pour annuler. Le bouton affiche ensuite le raccourci. Pour le désactiver sans le perdre, cliquez sur le bouton et décochez « Activer le raccourci clavier ». Les lettres et les chiffres demandent deux des touches Ctrl, Alt et Shift, et les touches F1 à F12 demandent Ctrl ou Alt. Alt+F4 et la touche Windows ne peuvent pas être utilisés.
- **Apparence :** choisissez la disposition, le style, l’animation et le thème, avec un aperçu.
- **Général :** choisissez la langue, si TaskbarPop démarre avec Windows et si un clic sur une application ouverte bascule vers sa fenêtre. Quatre options changent le comportement d’un groupe ouvert : « Fermer quand le pointeur s’éloigne » (désactivée au départ), « Afficher le nom des applications », « Afficher des points sous les applications ouvertes » et « Afficher l’astuce de nouvelle fenêtre ».
- **Sauvegarde et transfert :** en bas de la page « Général », choisissez « Exporter… » pour enregistrer les groupes, les paramètres et les icônes personnalisées dans un fichier. Sur un autre PC, ou pour revenir à un état antérieur, choisissez « Importer… ». Le contenu du fichier s’affiche d’abord ; l’importation remplace ensuite tous les groupes et paramètres actuels, sans les fusionner. Ils sont sauvegardés avant, et vous pouvez choisir « Annuler » pendant 30 secondes. Les mises à jour automatiques ne font pas partie du fichier : chaque PC garde son propre réglage. « Toujours exécuter en tant qu’administrateur » n’est conservé que si vous le cochez lors de l’importation. Les groupes qui portent un autre nom ou qui ne sont pas dans le fichier doivent être épinglés de nouveau à la barre des tâches.
- **À propos :** consultez la version, recherchez les mises à jour et choisissez si TaskbarPop se met à jour automatiquement. Sous « Signalement de problèmes », vous pouvez ouvrir le fichier journal, copier les informations de diagnostic et signaler un problème. Vous pouvez aussi ouvrir la page GitHub du projet et la licence.

Si vous renommez un groupe déjà épinglé, désépinglez-le puis épinglez-le de nouveau pour mettre à jour son nom dans la barre des tâches.

## Modifier les fichiers de configuration

Vous pouvez aussi modifier les groupes en mode texte dans `%USERPROFILE%\.taskbarpop\groups.json` :

```json
{
  "groups": [
    {
      "id": "dev",
      "name": "Développement",
      "items": [
        { "name": "VS Code", "appId": "Microsoft.VisualStudioCode" },
        { "name": "Mes projets", "path": "%USERPROFILE%\\repos" },
        { "name": "GitHub", "path": "https://github.com" }
      ]
    }
  ]
}
```

- `id` : lettres minuscules sans accent, chiffres et tirets, 32 caractères au maximum. Ne le changez plus une fois le groupe épinglé.
- `name` : le nom affiché. C’est aussi le nom du raccourci.
- `items` : 12 au maximum. Donnez à chacun un `appId` ou un `path`. Le `path` peut être un programme, un fichier, un dossier, un raccourci ou une adresse web. Écrivez chaque barre oblique inverse sous la forme `\\`.
- `admin` : facultatif, dans une application. Avec `true`, cette application est toujours exécutée en tant qu’administrateur.
- `icon` : ajouté à un groupe ou à une application quand vous choisissez votre propre image dans les paramètres. C’est le nom d’un fichier de `%USERPROFILE%\.taskbarpop\custom-icons`. Supprimez-le pour retrouver l’icône d’origine.
- `hotkey` : facultatif, dans un groupe. C’est le raccourci clavier qui ouvre le groupe, par exemple `"Ctrl+Alt+1"`. Il suit les mêmes règles que dans les paramètres ; s’il ne les respecte pas, il est ignoré. Si deux groupes ont le même raccourci, il ne fonctionne que pour le premier.
- `hotkeyOff` : facultatif, dans un groupe. `true` désactive le raccourci du groupe, mais le conserve dans le fichier. Un autre groupe peut alors utiliser le même raccourci.

Pour trouver un `appId`, remplacez `code` par une partie du nom de l’application :

```powershell
Get-StartApps code
```

Les changements d’applications apparaissent à la prochaine ouverture du groupe. Après avoir ajouté, supprimé ou renommé un groupe, exécutez cette commande pour mettre à jour les raccourcis, puis épinglez les nouveaux groupes :

```powershell
& "$env:USERPROFILE\.taskbarpop\app\TaskbarPop.exe" --install
```

Un raccourci clavier ajouté ou modifié ici fonctionne après l’ouverture d’un groupe ou le redémarrage de TaskbarPop.

La fenêtre des paramètres et le glisser-déposer dans un groupe ouvert modifient tous deux `groups.json`, que TaskbarPop sauvegarde dans `%USERPROFILE%\.taskbarpop\backups`. La fenêtre des paramètres le sauvegarde avant sa première modification. Le glisser-déposer le sauvegarde avant la première modification de la journée, puis de nouveau si le fichier a été modifié ailleurs entre-temps. Les 10 sauvegardes les plus récentes sont conservées, ainsi que le fichier d’origine. Quand TaskbarPop modifie le fichier, les commentaires et la mise en forme sont perdus.

La disposition, le style, l’animation, le thème, la langue, l’effet d’un clic sur une application ouverte, les quatre options des groupes ouverts et les mises à jour automatiques se trouvent dans `settings.json`, dans le même dossier :

| Paramètre | Valeurs |
|---|---|
| `layout` | `arc`, `grid` |
| `style` | `circle`, `fan`, `bare` |
| `feel` | `smooth`, `soft`, `bouncy` |
| `theme` | `system`, `light`, `dark` |
| `language` | `system`, `en`, `zh-Hant`, `zh-Hans`, `ja`, `ko`, `es`, `pt-BR`, `fr`, `de` |
| `whenRunning` | `switch`, `launch` |
| `collapseOnLeave` | `on`, `off` |
| `showNames` | `on`, `off` |
| `showDots` | `on`, `off` |
| `showHint` | `on`, `off` |
| `autoUpdate` | `on`, `off` |

## Taille et ressources

| Élément | Mesure (version 2.6.0) |
|---|---|
| Mémoire en arrière-plan | 10,6 Mo dans la colonne « Mémoire » du Gestionnaire des tâches (14,0 Mo d’octets privés), mesure faite avec la version 2.5.0 |
| Processeur au repos | 0 % (0 ms de temps processeur en 60 secondes) |
| Programme d’installation | 7,3 Mo |
| Une fois installé | 28,5 Mo, programme de désinstallation compris |

Mesuré avec la version 2.6.0, sauf la mémoire, mesurée avec la version 2.5.0 après 6 minutes en arrière-plan. Le PC était sous Windows 11 26H2 (build 26300.10251), avec un Intel Core i9-10900KF et 32 Go de mémoire (64 Go lors de la mesure de la mémoire utilisée). Les valeurs peuvent être différentes sur votre PC. La fenêtre des paramètres est un programme distinct qui ne s’exécute que lorsqu’elle est ouverte ; elle n’est donc pas comptée. Pour mesurer sur votre PC, exécutez `pwsh scripts\measure.ps1` depuis le code source.

## Comparaison avec d’autres outils

D’après la page officielle de chaque outil et, pour Taskbar Groups, également les notes de version, consultées le 30 décembre 2026 : [Taskbar Groups](https://github.com/tjackenpacken/taskbar-groups), [Stacky](https://github.com/pawelt/stacky) et [Start11](https://www.stardock.com/products/start11/). « Non mentionné » signifie que ces sources n’en parlent pas, pas que la fonction n’existe pas.

| Caractéristique | TaskbarPop | Taskbar Groups | Stacky | Start11 |
|---|---|---|---|---|
| Prix et licence | Gratuit, MIT | Gratuit, MIT | Gratuit, Apache-2.0 | Payant, commercial |
| État des versions | [Dernière version](../../../../releases/latest) | La dernière est la v0.2.0.0, une préversion | N’est plus maintenu | La dernière est la v3 |
| Versions de Windows | 11 et 10 (22H2), 64 bits | Non mentionné | Non mentionné | 11 et 10 |
| Fonctionnement | Des icônes de groupe dans la barre des tâches de Windows s’ouvrent en arc ou en grille | Un raccourci épinglé à la barre des tâches ouvre un groupe | Un dossier de raccourcis devient un menu dans la barre des tâches | Remplace le menu Démarrer et personnalise la barre des tâches ; Alt + glisser regroupe des applications de la barre des tâches |
| Contenu d’un groupe | Jusqu’à 12 applications, fichiers, dossiers, raccourcis et sites web | Applications, dossiers, raccourcis .lnk et jeux Steam | Raccourcis | Applications de la barre des tâches ; un groupe épinglé peut lancer plusieurs applications en un clic |
| Raccourci clavier pour ouvrir un groupe | Oui | Non mentionné | Non mentionné | Non mentionné |
| Touches dans un groupe ouvert | Flèches et Entrée ; 1–0 ouvrent les éléments, Ctrl+Entrée ouvre tous ceux qui ne le sont pas encore | 1–0 ouvrent les éléments, Ctrl+Entrée ouvre tout | Non mentionné | Non mentionné |
| Basculer vers une fenêtre déjà ouverte | Oui | Non mentionné | Non mentionné | Non mentionné |
| Icônes personnalisées | PNG, JPG, BMP, ICO, ou l’icône d’un programme ou d’un raccourci | PNG, JPG, ICO, EXE, LNK | Non mentionné | Non mentionné |
| Mises à jour automatiques | Oui, désactivables | Non mentionné | Non mentionné | Non mentionné |
| Langues de l’interface | 9 | Non mentionné | Non mentionné | 9 |
| Position de la barre des tâches | En bas de l’écran uniquement | Également verticale et en haut | Non mentionné | Également verticale |
| Programme d’installation signé numériquement | Pas encore | Non mentionné | Non mentionné | Non mentionné |

## Confidentialité et connexions

TaskbarPop ne collecte aucune donnée : pas de compte, pas de statistiques d’utilisation, pas de publicité. Il ne se connecte à Internet que dans deux cas :

- **Mises à jour :** il se connecte à GitHub une fois par jour pour rechercher une nouvelle version, ainsi que lorsque vous choisissez « Rechercher les mises à jour ». Pour qu’il ne le fasse plus chaque jour, ouvrez la fenêtre des paramètres, choisissez « À propos » et désactivez « Mettre à jour automatiquement ».
- **Icônes des sites web :** quand vous ajoutez un site web avec « Ajouter un site web… » sans choisir d’icône, il demande une fois son icône (`/favicon.ico`) à ce site. Si le site redirige, il suit la redirection jusqu’à l’emplacement indiqué, 3 fois au maximum. Il n’envoie aucun cookie et ne lit pas la page. Si vous choisissez votre propre icône, il ne se connecte pas.

Vos groupes, vos paramètres et vos icônes sont stockés uniquement sur votre PC, dans `%USERPROFILE%\.taskbarpop`. « Copier les informations de diagnostic » copie seulement du texte dans le Presse-papiers ; rien n’est envoyé tant que vous ne le collez pas vous-même quelque part.

## Désinstallation

1. Faites un clic droit sur chaque groupe de la barre des tâches et désépinglez-le.
2. Dans Windows, ouvrez Paramètres → Applications → Applications installées (« Applications et fonctionnalités » sous Windows 10), trouvez TaskbarPop et choisissez « Désinstaller ».

Vos groupes et vos paramètres restent dans `%USERPROFILE%\.taskbarpop` en cas de réinstallation. Supprimez ce dossier si vous n’en voulez plus.

## Développement

Consultez le [guide de développement (en anglais)](../development.md) pour compiler, tester ou traduire TaskbarPop.

## Licence

TaskbarPop est distribué sous [licence MIT](../../LICENSE).
