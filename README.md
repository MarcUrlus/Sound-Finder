<p align="center">
  <img src="assets/soundfinder_256.png" width="128" alt="Icône SoundFinder">
</p>

<h1 align="center">SoundFinder</h1>

<p align="center">
  <strong>Explorez, écoutez, extrayez et partagez votre bibliothèque sonore locale — sans installation, sans Python et sans droits administrateur.</strong>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/Licence-MIT-yellow.svg" alt="Licence MIT"></a>
  <a href="https://github.com/MarcUrlus/Sound-Finder/releases"><img src="https://img.shields.io/badge/Windows-64%20bits-blue.svg" alt="Windows 64 bits"></a>
  <a href="https://github.com/MarcUrlus/Sound-Finder/releases"><img src="https://img.shields.io/github/v/release/MarcUrlus/Sound-Finder?label=version" alt="Dernière version"></a>
</p>

---

## Pourquoi SoundFinder ?

Quand on travaille avec une grande banque de sons (des milliers de fichiers répartis dans des dossiers), retrouver « ce petit souffle entendu la semaine dernière » prend souvent plus de temps que de créer le son soi-même. SoundFinder indexe votre dossier, dessine la forme d'onde, retient vos favoris et vous laisse glisser le son — ou seulement un extrait — directement dans votre logiciel de montage.

L'application est un exécutable Windows autonome. Elle n'installe rien, n'envoie rien sur Internet et n'a besoin ni de Python, ni de ffmpeg, ni de droits administrateur.

## Fonctionnalités

- **Import rapide** d'un dossier entier (récursif) ou de fichiers individuels, avec analyse parallèle et cache des métadonnées : les visites suivantes sont quasi instantanées.
- **Formats pris en charge** : WAV, MP3, FLAC, OGG / OGA.
- **Lecture immédiate** avec waveform interactive : cliquez ou glissez sur la forme d'onde pour vous déplacer à l'endroit exact.
- **Points In / Out** et boutons de réglage fin (±0,5 s) pour isoler un passage.
- **Enregistrer la sélection** en WAV sous un nouveau nom, ou **glisser l'extrait** directement dans Resolve/Fairlight, Reaper, SoundCraft ou l'Explorateur. Le fichier glissé ne contient que la portion choisie.
- **Glisser une ligne** du tableau pour déposer le fichier entier dans un autre logiciel.
- **Favoris** : marquez un son d'un cœur, filtrez sur les favoris, puis ouvrez la fenêtre « Tagged sounds... » pour voir tous les chemins, copier les liens ou les glisser dans un projet. `SoundFinder.exe --tagged` ouvre directement cette fenêtre.
- **Regroupement par dossier d'origine**, avec en-têtes repliables d'un clic. L'état des dossiers repliés est mémorisé. Le regroupement peut être désactivé dans les préférences.
- **Recherche** instantanée par nom, navigation au clavier et sauts de 3 secondes pendant l'écoute.
- **Export SoundCraft (optionnel)** : ajout incrémental des favoris à la session en cours, sans doublons, avec détection automatique de l'installation ou chemin configurable dans les paramètres.
- **Préférences persistantes** (thème clair/sombre, volume, regroupement, chemin SoundCraft) stockées dans `%APPDATA%\SoundFinder`.

## Téléchargement

1. Ouvrez l'onglet **[Releases](https://github.com/MarcUrlus/Sound-Finder/releases)**.
2. Téléchargez `SoundFinder_V0.10.1_Windows64.zip`.
3. Décompressez le fichier, puis lancez `SoundFinder.exe`.

Aucune installation n'est requise. Le fichier peut être placé sur un disque dur externe ou dans un dossier personnel.

## Prise en main

1. Cliquez sur **Add folder...** et choisissez le dossier racine de votre banque de sons. L'analyse parcourt tous les sous-dossiers.
2. Cliquez sur une ligne pour écouter le son. La forme d'onde apparaît en bas.
3. Placez les points **In** et **Out** (boutons ou glisser sur la waveform), puis :
   - **Save selection...** enregistre l'extrait en WAV ;
   - le bouton d'extrait à côté permet de le glisser dans votre logiciel ;
4. Cliquez sur le **cœur** pour taguer un son, puis sur **Tagged sounds...** pour retrouver tous ses liens.

## Raccourcis clavier

| Touche | Action |
|---|---|
| `↑` / `↓` | Son précédent / suivant (les dossiers repliés sont ignorés) |
| `←` / `→` | Reculer / avancer de 3 secondes pendant l'écoute |
| `Espace` | Lecture / arrêt |
| `Échap` | Fermer la recherche ou le champ actif |

Les flèches sont ignorées quand le champ de recherche a le focus.

## Confidentialité

SoundFinder fonctionne **entièrement en local**. Il ne contacte aucun serveur et ne collecte aucune donnée. Ses préférences, son cache et ses extraits temporaires sont écrits uniquement dans :

```
%APPDATA%\SoundFinder\
```

Aucun droit administrateur n'est nécessaire.

## Compiler depuis les sources

Rust 1.75 ou plus récent est nécessaire.

```powershell
git clone https://github.com/MarcUrlus/Sound-Finder.git
cd soundfinder
cargo build --release
```

L'exécutable produit est `target\release\SoundFinder.exe`. Les tests (y compris les tests de bout en bout sur une vraie bibliothèque et le vrai CLI SoundCraft, si présent) se lancent avec :

```powershell
cargo test
```

## Soutenir le projet

Si SoundFinder vous fait gagner du temps, vous pouvez offrir un café à l'auteur :

- [Buy Me a Coffee](https://buymeacoffee.com/marcurlus)
- ou utilisez le bouton **Sponsor** de la page GitHub une fois `.github/FUNDING.yml` renseigné.

Le parrainage est totalement facultatif : l'application reste gratuite, libre et sans limitation.

## Crédits

Développé par **Marc Urlus** avec Vibecoding et Deepseek 4.1 Flash.

## Licence

Distribué sous licence [MIT](LICENSE). Vous pouvez l'utiliser, le modifier et le redistribuer librement, y compris commercialement, à condition de conserver l'avis de copyright.
