<p align="center">
  <img src="assets/logo.svg" width="128" height="128" alt="FlashFind">
</p>

<h1 align="center">FlashFind</h1>

<p align="center">
  <b>Retrouvez n’importe quel fichier instantanément — par son nom, son contenu ou son sens.</b><br>
  100 % local, rapide et respectueux de votre vie privée · Windows · Linux · macOS
</p>

<p align="center">
  <a href="https://github.com/chemce/FlashFind/releases/latest"><strong>Télécharger la dernière version</strong></a>
</p>

---

## Captures d’écran

### Thème sombre — recherche PDF & correction des fautes de frappe
![FlashFind en thème sombre](docs/screenshot-dark.jpg)

### Thème clair — recherche par texte dans les images (OCR)
![FlashFind en thème clair](docs/screenshot-light.jpg)

### Paramètres — recherche sémantique locale & personnalisation
![Paramètres de FlashFind](docs/screenshot-settings.jpg)

---

## Fonctionnalités principales

- **Instantané** : résultats affichés à chaque frappe, même sur des dizaines de milliers de fichiers.
- **Noms et contenus** : recherche dans les PDF, Word, Excel, PowerPoint, OpenDocument, RTF, EPUB, pages web, fichiers texte et code.
- **OCR intégré** : lit le texte dans vos scans et photos (via Windows, macOS Vision ou Tesseract sur Linux) et surligne les occurrences directement sur l’image.
- **Recherche sémantique locale** : retrouve des fichiers par le sens (FR / EN / AR) sans connexion Internet, avec support optionnel de modèles locaux **ONNX / GGUF**.
- **Tolérance aux fautes de frappe** : *« recu payement »* retrouve automatiquement *« paiement »* et *« payment »*.
- **Aperçu interactif** : zoom à la molette centré sur le curseur et déplacement de la vue par clic gauche maintenu.
- **Contrôle de l’indexation** : bouton **Passer** à côté de la barre de progression pour ignorer immédiatement un fichier trop long à analyser.
- **Lanceur rapide** : appuyez sur `Ctrl+Alt+Shift` pour ouvrir une barre de recherche compacte par-dessus vos fenêtres (se ferme dès que vous cliquez ailleurs).
- **Discret en arrière-plan** : cliquer sur `X` garde FlashFind actif dans la zone de notification (`Alt+Shift+Space` pour afficher/masquer la fenêtre complète).
- **100 % privé** : tout reste sur votre ordinateur.

---

## Installation

### Windows
Téléchargez l’installeur `flashfind-0.9.2-windows-x64-setup.exe` (avec raccourcis Bureau et Menu Démarrer) ou l’archive portable `flashfind-0.9.2-windows-x64.zip` depuis la page des [**Releases**](https://github.com/chemce/FlashFind/releases/latest).

### Compiler depuis les sources (Windows, Linux, macOS)
Avec [Rust](https://rustup.rs) installé :

```sh
git clone https://github.com/chemce/FlashFind
cd FlashFind
cargo build --release -p flashfind -p flashfind-cli
```

Les exécutables sont générés dans `target/release/`.

---

## Raccourcis utiles

| Raccourci | Action |
| --- | --- |
| `Ctrl+Alt+Shift` | Ouvrir / fermer le **Lanceur rapide** |
| `Alt+Shift+Space` | Afficher / masquer la fenêtre complète |
| `F3` | Aller à l’occurrence suivante dans l’aperçu |
| `F5` | Relancer une analyse des dossiers |
| `F1` | Afficher l’aide des filtres de recherche |
| `Ctrl+Q` | Quitter complètement FlashFind |

---

## Exemples de filtres

- `ext:pdf` — uniquement les fichiers PDF
- `type:image` — uniquement les images
- `in:Downloads` — chercher dans un dossier précis
- `modified:today` — fichiers modifiés aujourd’hui
- `size:>10mb` — fichiers de plus de 10 Mo

---

---

## À propos

Développé par **Ait kheddache**  
- GitHub : https://github.com/chemce/FlashFind  
- Email : chemce512@gmail.com  
- WhatsApp : +213 557 99 30 68

---

## Licence

[MIT](LICENSE)
