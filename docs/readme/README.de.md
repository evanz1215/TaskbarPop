# TaskbarPop

[English](../../README.md) · [繁體中文](README.zh-Hant.md) · [简体中文](README.zh-Hans.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [Français](README.fr.md) · **Deutsch**

Behalten Sie ein Dutzend Apps griffbereit, ohne die Taskleiste zu füllen. TaskbarPop fasst sie in wenigen Gruppensymbolen zusammen: Ein Klick, und die Apps erscheinen darüber. Sie können sie öffnen, zu ihrem Fenster wechseln oder Dateien darauf ziehen.

<img src="../images/demo.gif" width="720" alt="Eine Gruppe öffnen, eine Datei vom Desktop hinzufügen, Symbole sortieren, eine Datei mit einer App öffnen, zu einem geöffneten Fenster wechseln und die Rasteranordnung">

*Der Reihe nach: eine Gruppe öffnen, eine Datei vom Desktop hineinziehen, durch Ziehen sortieren, eine Datei zum Öffnen auf einer App ablegen, zu einem bereits geöffneten Fenster wechseln und die Rasteranordnung. Der Desktop ist eine Illustration, die Gruppen zeichnet TaskbarPop selbst.*

<img src="../images/before-after.png" width="732" alt="Vorher und nachher: zwölf App-Symbole in der Taskleiste und dieselben Apps in drei Gruppen">

*Oben: 12 Apps, 12 Symbole. Unten: dieselben 12 Apps in drei Gruppen, eine davon geöffnet.*

- **Mehr Ordnung.** Ein Symbol fasst bis zu 12 Apps, Dateien, Ordner oder Websites zusammen.
- **Ziehen und ablegen.** Ziehen Sie Dateien vom Desktop hinein, sortieren Sie Symbole durch Ziehen oder legen Sie eine Datei zum Öffnen auf einer App ab.
- **Schnell eingerichtet.** Beim ersten Start findet TaskbarPop gängige Apps auf Ihrem PC und schlägt Gruppen vor.
- **Zurück zum Fenster.** Geöffnete Apps haben unten einen kleinen Punkt. Ein Klick auf die App holt ihr Fenster in den Vordergrund.
- **Ganz nach Geschmack.** Zwei Anordnungen, drei Stile, drei Animationen und helles oder dunkles Design.
- **9 Sprachen.** TaskbarPop folgt der Anzeigesprache von Windows, oder Sie wählen selbst.

<img src="../images/styles.png" width="732" alt="Die drei Stile: Kreise, Gemeinsamer Hintergrund und Nur Symbole">

*Stile von links nach rechts: Kreise, Gemeinsamer Hintergrund, Nur Symbole.*

## Installation

Sie benötigen Windows 11 oder Windows 10 (22H2) in der 64-Bit-Version mit der Taskleiste am unteren Bildschirmrand. Administratorrechte oder zusätzliche Software sind nicht nötig.

1. Laden Sie `TaskbarPop-Setup-x.y.z.exe` aus der [neuesten Version](../../../../releases/latest) herunter und führen Sie die Datei aus.
2. Das Installationsprogramm ist nicht signiert. Windows zeigt daher möglicherweise „Der Computer wurde durch Windows geschützt“ an. Wenn Sie der Quelle vertrauen, wählen Sie „Weitere Informationen“ und dann „Trotzdem ausführen“.
3. Auf der letzten Seite gibt es zwei Optionen: „Desktop-Symbol erstellen“ und „TaskbarPop starten“. Deaktivieren Sie, was Sie nicht möchten.

Beim ersten Öffnen führt TaskbarPop Sie durch drei Schritte:

1. **Apps für Ihre Gruppen auswählen.** Jede ausgewählte Kategorie wird zu einer Gruppe. Sie können später alles ändern.
2. **Gruppen zur Taskleiste hinzufügen.** Wählen Sie für jede Gruppe „Zur Taskleiste hinzufügen“ und dann „Ja“, falls Windows fragt.
3. **Mit Windows starten.** Schalten Sie dies ein, damit der erste Klick nach dem Start schnell reagiert.

Die letzten beiden Schritte können Sie überspringen und später im Einstellungsfenster nachholen.

TaskbarPop läuft im Hintergrund weiter und zeigt am rechten Ende der Taskleiste ein blaues Symbol mit drei weißen Punkten. Windows blendet es möglicherweise unter „^“ aus. Ziehen Sie es heraus, wenn Sie es immer sehen möchten.

## Updates

TaskbarPop stellt einmal am Tag eine Verbindung zu GitHub her und sucht nach einer neuen Version. Sie wird heruntergeladen und installiert, sobald Sie den PC 5 Minuten nicht verwendet haben und keine App im Vollbildmodus läuft. Gruppen, Einstellungen und angeheftete Symbole bleiben erhalten. Bei einer getakteten Verbindung sucht TaskbarPop nicht von selbst nach Updates und lädt auch keine herunter.

- **Ausschalten:** Öffnen Sie das Einstellungsfenster, wählen Sie „Info“ und schalten Sie „Automatisch aktualisieren“ aus. TaskbarPop sucht dann nicht mehr von selbst nach Updates. Womit es sich verbindet, steht unter [Datenschutz und Verbindungen](#datenschutz-und-verbindungen).
- **Sofort aktualisieren:** Wählen Sie auf derselben Seite „Nach Updates suchen“ und dann „Jetzt aktualisieren“. Das geht auch, wenn automatische Updates ausgeschaltet sind.
- **Von Hand aktualisieren:** Laden Sie das Installationsprogramm aus der [neuesten Version](../../../../releases/latest) herunter und führen Sie es aus. Bei Version 1.0.0 ist das einmal nötig, weil sie sich nicht selbst aktualisiert. So reparieren Sie TaskbarPop auch, wenn während eines Updates der Strom ausgefallen ist.

## Eine Gruppe in der Taskleiste anzeigen

Öffnen Sie TaskbarPop über das Startmenü, wählen Sie eine Gruppe aus und aktivieren Sie „In der Taskleiste anzeigen“. Wählen Sie „Ja“, falls Windows fragt. Machen Sie das einmal für jede Gruppe.

- **Windows fragt nicht:** Windows 10 fragt nie. Prüfen Sie unter Windows 11, ob die Windows-Benachrichtigungen eingeschaltet sind. Wenn Sie zuvor „Nein“ gewählt haben, müssen Sie den PC eventuell neu starten.
- **Eine Gruppe aus der Taskleiste entfernen:** Klicken Sie mit der rechten Maustaste auf das Symbol und wählen Sie „Von Taskleiste lösen“. Unter Windows 10 können Sie auch das Kontrollkästchen deaktivieren. Windows 11 erlaubt es Programmen nicht, Symbole zu lösen. Dort hat das Deaktivieren daher keine Wirkung.
- **Verknüpfungen im Startmenü:** Angeheftete Gruppen erscheinen auch im Ordner `TaskbarPop` im Startmenü. Windows benötigt diese Verknüpfungen, bitte löschen Sie sie nicht.
- **„In der Taskleiste anzeigen“ fehlt:** Ihre Windows-Version unterstützt das nicht. Öffnen Sie `%USERPROFILE%\.taskbarpop\shortcuts`, klicken Sie mit Umschalt + Rechtsklick auf die Verknüpfung der Gruppe und wählen Sie „An Taskleiste anheften“.

## Verwendung

| Ziel | So geht’s |
|---|---|
| Gruppe öffnen oder schließen | Klicken Sie auf das Symbol. Esc oder ein Klick an eine andere Stelle schließt sie ebenfalls. |
| Gruppe mit der Tastatur öffnen | Drücken Sie die Tastenkombination der Gruppe, zum Beispiel Ctrl+Alt+1 (Ctrl ist die Strg-Taste). Die erste App ist bereits ausgewählt, Sie können also sofort die Pfeiltasten links und rechts und die Eingabetaste verwenden. Drücken Sie die Tastenkombination erneut, um die Gruppe zu schließen. Die Tastenkombination legen Sie in den Einstellungen auf der Seite „Gruppen“ fest. |
| App öffnen | Klicken Sie darauf, oder wählen Sie sie mit den Pfeiltasten links und rechts aus und drücken Sie die Eingabetaste. Im Raster wechseln Sie mit den Pfeiltasten nach oben und unten die Zeile. Ist die App bereits geöffnet, wechseln Sie so zu ihrem Fenster. |
| App mit einer Taste öffnen | Drücken Sie in einer geöffneten Gruppe 1 bis 9 für die ersten neun Apps oder 0 für die zehnte. Der Ziffernblock funktioniert auch. Mit gedrückter Umschalttaste wird die App erneut gestartet, auch wenn sie schon geöffnet ist. |
| Alles in einer Gruppe öffnen | Drücken Sie in der geöffneten Gruppe Strg+Eingabe, oder klicken Sie mit der rechten Maustaste auf eine App und wählen Sie „Alle öffnen“. Apps, die bereits ein Fenster geöffnet haben, werden übersprungen. Dateien, Ordner und Websites werden immer geöffnet. |
| Geöffnete App erneut starten | Klicken Sie mit der rechten Maustaste darauf und wählen Sie „Neues Fenster öffnen“. Sie können auch mit gedrückter Umschalttaste oder mit der mittleren Maustaste darauf klicken. |
| Ein Fenster einer App auswählen | Klicken Sie mit der rechten Maustaste darauf und wählen Sie das Fenster oben im Menü aus. Die Fenster werden aufgeführt, wenn die App zwei oder mehr hat, höchstens 9, das zuletzt verwendete zuerst. |
| App als Administrator ausführen | Klicken Sie mit der rechten Maustaste darauf und wählen Sie „Als Administrator ausführen“. Wenn Sie das immer möchten, wählen Sie „Immer als Administrator ausführen“ oder klicken Sie in den Einstellungen auf den Schild neben der App. Windows fragt möglicherweise trotzdem nach. Die Optionen erscheinen nur bei Apps, die das unterstützen. |
| Etwas zu einer Gruppe hinzufügen | Öffnen Sie die Gruppe und ziehen Sie Dateien, Ordner oder Verknüpfungen vom Desktop oder aus dem Explorer auf eine freie Stelle der Gruppe. Ihre Dateien bleiben, wo sie sind. |
| Datei mit einer App öffnen | Öffnen Sie die Gruppe und ziehen Sie die Datei vom Desktop oder aus dem Explorer auf die App. Verknüpfungen, Programme und Ordner werden stattdessen zur Gruppe hinzugefügt. |
| Apps sortieren | Ziehen Sie ein Symbol in der geöffneten Gruppe an die neue Stelle. |
| App in eine andere Gruppe verschieben | Ziehen Sie das Symbol auf das Symbol der anderen Gruppe in der Taskleiste. Diese Gruppe muss dort angeheftet und sichtbar sein. |
| Anordnung ändern | Öffnen Sie die Einstellungen, wählen Sie „Darstellung“ und dann unter „Anordnung“ die Option „Bogen“ oder „Raster“. Das gilt für alle Gruppen. |
| Stil ändern | Klicken Sie in einer geöffneten Gruppe mit der rechten Maustaste auf eine App und wählen Sie „Kreise“, „Gemeinsamer Hintergrund“ oder „Nur Symbole“. |
| Einstellungen öffnen | Klicken Sie am rechten Ende der Taskleiste auf das TaskbarPop-Symbol, oder öffnen Sie TaskbarPop über das Startmenü. |
| Beenden | Klicken Sie am rechten Ende der Taskleiste mit der rechten Maustaste auf das TaskbarPop-Symbol und wählen Sie „Beenden“. Ein Klick auf eine Gruppe startet es wieder. |

Beim Ziehen steht neben dem Zeiger, was beim Loslassen passiert. Vorher ändert sich nichts. Zum Abbrechen drücken Sie Esc oder lassen Sie an einer anderen Stelle los.

Ein kleiner Punkt unter einer App bedeutet, dass sie ein geöffnetes Fenster hat. Sind es mehrere, wechseln Sie zum zuletzt verwendeten, und jeder weitere Klick wechselt der Reihe nach zu den anderen. Bei zwei Fenstern sind es zwei Punkte, bei drei oder mehr drei. Eine App, die nur ein Symbol am rechten Ende der Taskleiste und kein Fenster hat, hat keinen Punkt. Ein Klick startet sie wie gewohnt.

Tastenkombinationen funktionieren nur, solange TaskbarPop ausgeführt wird. Aktivieren Sie deshalb am besten „Mit Windows starten“. Eine Gruppe, die nicht an die Taskleiste angeheftet ist, öffnet sich unten in der Mitte des Bildschirms, auf dem sich der Mauszeiger befindet. Auf Tastaturen mit AltGr-Taste entspricht AltGr der Kombination Ctrl+Alt. Eine Tastenkombination wie Ctrl+Alt+Q kann deshalb verhindern, dass Sie das Zeichen eingeben können, das Sie mit AltGr+Q erhalten.

## Einstellungen

<img src="../images/settings.png" width="700" alt="Die Seite „Gruppen“ im Einstellungsfenster">

Änderungen werden automatisch gespeichert und gelten, sobald Sie das nächste Mal eine Gruppe öffnen.

- **Gruppen:** Gruppen hinzufügen, umbenennen und löschen. Apps hinzufügen, entfernen und sortieren. Sie können auch Dateien und Verknüpfungen in eine Gruppe ziehen. Klicken Sie auf das Symbol einer Gruppe oder App, um ein eigenes Bild zu verwenden: PNG, JPG, BMP, ICO oder das Symbol eines Programms oder einer Verknüpfung. Mit „Website hinzufügen…“ fügen Sie eine Website hinzu: Name und Symbol sind optional, und ohne Symbol versucht TaskbarPop, das Symbol der Website zu verwenden. Nicht gefundene Elemente werden markiert, und mit „Suchen…“ können Sie den neuen Speicherort angeben. Um einer Gruppe eine Tastenkombination zuzuweisen, klicken Sie unter dem Gruppennamen auf die kleine Schaltfläche „Tastenkombination“. Klicken Sie im geöffneten Fenster auf das Feld und drücken Sie die gewünschten Tasten, zum Beispiel Ctrl+Alt+1. Die Tastenkombination wird sofort gespeichert; mit Esc brechen Sie ab. Danach steht sie auf der Schaltfläche. Um sie auszuschalten, ohne sie zu verlieren, klicken Sie auf die Schaltfläche und deaktivieren Sie „Tastenkombination aktivieren“. Buchstaben und Ziffern benötigen zwei der Tasten Ctrl, Alt und Shift, F1 bis F12 benötigen Ctrl oder Alt. Alt+F4 und die Windows-Taste können nicht verwendet werden.
- **Darstellung:** Anordnung, Stil, Animation und Design mit Vorschau auswählen.
- **Allgemein:** Sprache wählen und festlegen, ob TaskbarPop mit Windows startet und ob ein Klick auf eine geöffnete App zu ihrem Fenster wechselt. Vier Schalter legen fest, wie sich eine geöffnete Gruppe verhält: „Schließen, wenn der Zeiger sich entfernt“ (anfangs ausgeschaltet), „App-Namen anzeigen“, „Punkte für ausgeführte Apps anzeigen“ und „Tipp zum neuen Fenster anzeigen“.
- **Sichern und übertragen:** Wählen Sie ganz unten auf der Seite „Allgemein“ die Option „Exportieren…“, um Gruppen, Einstellungen und eigene Symbole in einer Datei zu speichern. Auf einem anderen PC, oder um zu einem früheren Stand zurückzukehren, wählen Sie „Importieren…“. Zuerst wird der Inhalt der Datei angezeigt. Beim Importieren werden alle aktuellen Gruppen und Einstellungen ersetzt, nicht zusammengeführt. Vorher werden sie gesichert, und 30 Sekunden lang können Sie „Rückgängig“ wählen. Automatische Updates sind nicht in der Datei enthalten, jeder PC behält also seine eigene Einstellung. „Immer als Administrator ausführen“ bleibt nur erhalten, wenn Sie es beim Importieren auswählen. Gruppen, die anders heißen oder nicht in der Datei sind, müssen Sie erneut an die Taskleiste anheften.
- **Info:** Version ansehen, nach Updates suchen und festlegen, ob sich TaskbarPop automatisch aktualisiert. Unter „Problemberichte“ können Sie die Protokolldatei öffnen, Diagnoseinformationen kopieren und ein Problem melden. Außerdem können Sie die GitHub-Projektseite und die Lizenz öffnen.

Wenn Sie eine bereits angeheftete Gruppe umbenennen, lösen Sie sie und heften Sie sie erneut an, damit der Name in der Taskleiste aktualisiert wird.

## Einstellungsdateien bearbeiten

Sie können Ihre Gruppen auch als Text in `%USERPROFILE%\.taskbarpop\groups.json` bearbeiten:

```json
{
  "groups": [
    {
      "id": "dev",
      "name": "Entwicklung",
      "items": [
        { "name": "VS Code", "appId": "Microsoft.VisualStudioCode" },
        { "name": "Meine Projekte", "path": "%USERPROFILE%\\repos" },
        { "name": "GitHub", "path": "https://github.com" }
      ]
    }
  ]
}
```

- `id`: Kleinbuchstaben (a–z), Ziffern und Bindestriche, höchstens 32 Zeichen. Ändern Sie sie nach dem Anheften nicht mehr.
- `name`: der angezeigte Name. So heißt auch die Verknüpfung.
- `items`: höchstens 12. Geben Sie jeweils entweder `appId` oder `path` an. `path` kann ein Programm, eine Datei, ein Ordner, eine Verknüpfung oder eine Webadresse sein. Schreiben Sie jeden umgekehrten Schrägstrich als `\\`.
- `admin`: optional, bei einer App. Mit `true` wird diese App immer als Administrator ausgeführt.
- `icon`: steht bei einer Gruppe oder App, wenn Sie in den Einstellungen ein eigenes Bild auswählen. Es ist der Name einer Datei in `%USERPROFILE%\.taskbarpop\custom-icons`. Entfernen Sie den Eintrag, um zum ursprünglichen Symbol zurückzukehren.
- `hotkey`: optional, bei einer Gruppe. Die Tastenkombination, mit der die Gruppe geöffnet wird, zum Beispiel `"Ctrl+Alt+1"`. Es gelten dieselben Regeln wie in den Einstellungen; eine Tastenkombination, die sie nicht erfüllt, wird ignoriert. Haben zwei Gruppen dieselbe Tastenkombination, gilt sie nur für die erste.
- `hotkeyOff`: optional, bei einer Gruppe. `true` schaltet die Tastenkombination der Gruppe aus, behält sie aber in der Datei. Eine andere Gruppe kann dann dieselbe Tastenkombination verwenden.

Um eine `appId` zu finden, ersetzen Sie `code` durch einen Teil des App-Namens:

```powershell
Get-StartApps code
```

Änderungen an Apps sehen Sie, sobald Sie die Gruppe das nächste Mal öffnen. Wenn Sie eine Gruppe hinzugefügt, gelöscht oder umbenannt haben, aktualisieren Sie mit diesem Befehl die Verknüpfungen und heften Sie neue Gruppen an:

```powershell
& "$env:USERPROFILE\.taskbarpop\app\TaskbarPop.exe" --install
```

Eine Tastenkombination, die Sie hier hinzufügen oder ändern, funktioniert, nachdem Sie eine beliebige Gruppe geöffnet oder TaskbarPop neu gestartet haben.

Sowohl das Einstellungsfenster als auch das Ziehen in einer geöffneten Gruppe ändern `groups.json`. TaskbarPop sichert die Datei in `%USERPROFILE%\.taskbarpop\backups`: das Einstellungsfenster vor seiner ersten Änderung, beim Ziehen vor der ersten Änderung des Tages und erneut, wenn die Datei zwischendurch an anderer Stelle geändert wurde. Die 10 neuesten Sicherungen und die ursprüngliche Datei bleiben erhalten. Kommentare und Formatierung gehen verloren, wenn TaskbarPop die Datei ändert.

Anordnung, Stil, Animation, Design, Sprache, das Verhalten beim Klick auf eine geöffnete App, die vier Schalter für geöffnete Gruppen und automatische Updates stehen im selben Ordner in `settings.json`:

| Einstellung | Werte |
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

## Größe und Ressourcen

| Wert | Messung (Version 2.6.0) |
|---|---|
| Arbeitsspeicher im Hintergrund | 10,6 MB in der Spalte „Arbeitsspeicher“ des Task-Managers (14,0 MB private Bytes), gemessen mit Version 2.5.0 |
| CPU im Leerlauf | 0 % (0 ms Prozessorzeit in 60 Sekunden) |
| Installationsprogramm | 7,3 MB |
| Installiert | 28,5 MB einschließlich Deinstallationsprogramm |

Gemessen mit Version 2.6.0, außer dem Arbeitsspeicher: Dieser Wert stammt von Version 2.5.0 nach 6 Minuten im Hintergrund. Der PC lief unter Windows 11 26H2 (Build 26300.10251) mit einem Intel Core i9-10900KF und 32 GB Arbeitsspeicher (64 GB bei der Messung des Arbeitsspeichers). Auf Ihrem PC können die Werte abweichen. Das Einstellungsfenster ist ein eigenes Programm, das nur läuft, solange es geöffnet ist, und wird deshalb nicht mitgezählt. Um auf Ihrem PC zu messen, führen Sie `pwsh scripts\measure.ps1` aus dem Quellcode aus.

## Vergleich mit anderen Tools

Laut der offiziellen Seite des jeweiligen Tools, bei Taskbar Groups zusätzlich laut den Versionshinweisen, abgerufen am 30. Dezember 2026: [Taskbar Groups](https://github.com/tjackenpacken/taskbar-groups), [Stacky](https://github.com/pawelt/stacky) und [Start11](https://www.stardock.com/products/start11/). „Nicht erwähnt“ heißt, dass diese Quellen dazu nichts sagen, nicht, dass die Funktion fehlt.

| Merkmal | TaskbarPop | Taskbar Groups | Stacky | Start11 |
|---|---|---|---|---|
| Preis und Lizenz | Kostenlos, MIT | Kostenlos, MIT | Kostenlos, Apache-2.0 | Kostenpflichtig, kommerziell |
| Stand der Versionen | [Neueste Version](../../../../releases/latest) | Neueste ist v0.2.0.0, eine Vorabversion | Wird nicht mehr gepflegt | Neueste ist v3 |
| Windows-Versionen | 11 und 10 (22H2), 64 Bit | Nicht erwähnt | Nicht erwähnt | 11 und 10 |
| Funktionsweise | Gruppensymbole in der Windows-Taskleiste öffnen sich als Bogen oder Raster | Eine an die Taskleiste angeheftete Verknüpfung öffnet eine Gruppe | Ein Ordner mit Verknüpfungen wird zu einem Menü in der Taskleiste | Ersetzt das Startmenü und passt die Taskleiste an; Alt + Ziehen gruppiert Apps in der Taskleiste |
| Inhalt einer Gruppe | Bis zu 12 Apps, Dateien, Ordner, Verknüpfungen und Websites | Apps, Ordner, .lnk-Verknüpfungen und Steam-Spiele | Verknüpfungen | Apps in der Taskleiste; eine angeheftete Gruppe kann mehrere Apps mit einem Klick starten |
| Tastenkombination zum Öffnen einer Gruppe | Ja | Nicht erwähnt | Nicht erwähnt | Nicht erwähnt |
| Tasten in einer geöffneten Gruppe | Pfeiltasten und Eingabetaste; 1–0 öffnen Elemente, Strg+Eingabe öffnet alle noch nicht geöffneten | 1–0 öffnen Elemente, Strg+Eingabe öffnet alle | Nicht erwähnt | Nicht erwähnt |
| Zu einem bereits geöffneten Fenster wechseln | Ja | Nicht erwähnt | Nicht erwähnt | Nicht erwähnt |
| Eigene Symbole | PNG, JPG, BMP, ICO oder das Symbol eines Programms oder einer Verknüpfung | PNG, JPG, ICO, EXE, LNK | Nicht erwähnt | Nicht erwähnt |
| Automatische Updates | Ja, abschaltbar | Nicht erwähnt | Nicht erwähnt | Nicht erwähnt |
| Sprachen der Oberfläche | 9 | Nicht erwähnt | Nicht erwähnt | 9 |
| Position der Taskleiste | Nur am unteren Bildschirmrand | Auch vertikal und oben | Nicht erwähnt | Auch vertikal |
| Digital signiertes Installationsprogramm | Noch nicht | Nicht erwähnt | Nicht erwähnt | Nicht erwähnt |

## Datenschutz und Verbindungen

TaskbarPop sammelt keine Daten: Es gibt keine Konten, keine Nutzungsstatistiken und keine Werbung. Nur in zwei Fällen wird eine Internetverbindung hergestellt:

- **Updates:** TaskbarPop stellt einmal am Tag eine Verbindung zu GitHub her und sucht nach einer neuen Version. Dasselbe geschieht, wenn Sie „Nach Updates suchen“ wählen. Um die tägliche Suche abzuschalten, öffnen Sie das Einstellungsfenster, wählen Sie „Info“ und schalten Sie „Automatisch aktualisieren“ aus.
- **Website-Symbole:** Wenn Sie mit „Website hinzufügen…“ eine Website hinzufügen und kein Symbol auswählen, fragt TaskbarPop diese Website einmal nach ihrem Symbol (`/favicon.ico`). Leitet die Website weiter, folgt TaskbarPop der Weiterleitung zu ihrem Ziel, höchstens 3-mal. Dabei werden keine Cookies gesendet, und die Seite wird nicht gelesen. Wenn Sie ein eigenes Symbol auswählen, wird keine Verbindung hergestellt.

Ihre Gruppen, Einstellungen und Symbole werden nur auf Ihrem PC gespeichert, in `%USERPROFILE%\.taskbarpop`. „Diagnoseinformationen kopieren“ kopiert lediglich Text in die Zwischenablage. Es wird nichts gesendet, solange Sie ihn nicht selbst irgendwo einfügen.

## Deinstallation

1. Klicken Sie mit der rechten Maustaste auf jede Gruppe in der Taskleiste und wählen Sie „Von Taskleiste lösen“.
2. Öffnen Sie in Windows Einstellungen → Apps → Installierte Apps (unter Windows 10 „Apps & Features“), suchen Sie TaskbarPop und wählen Sie „Deinstallieren“.

Ihre Gruppen und Einstellungen bleiben für eine spätere Installation in `%USERPROFILE%\.taskbarpop`. Löschen Sie diesen Ordner, wenn Sie sie nicht behalten möchten.

## Entwicklung

Wie Sie TaskbarPop erstellen, testen oder übersetzen, steht in der [Entwicklungsanleitung (auf Englisch)](../development.md).

## Lizenz

TaskbarPop steht unter der [MIT-Lizenz](../../LICENSE).
