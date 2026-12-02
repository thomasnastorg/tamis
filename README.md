# Tamis

Application de bureau pour trier ses photos avec une IA qui fonctionne **uniquement en local** : doublons, photos floues, classement par thème, recherche en langage naturel, visages. Aucune donnée ne quitte la machine.

> **Statut** : phase 0 terminée (socle : bibliothèque, scan, miniatures, grille). Voir le [plan](docs/PLAN.md).

## Lancer l'application

Prérequis : Rust (stable), Node.js 20+, pnpm, et sur macOS les outils Xcode.

```sh
pnpm install
pnpm tauri dev      # mode développement
pnpm tauri build    # application empaquetée (.app / .dmg)
```

Tests du backend :

```sh
cd src-tauri && cargo test
```

## Organisation du code

```
src/                    Interface (React + TypeScript)
  api.ts                Appels au backend, typés
  components/           Barre latérale, grille virtualisée, panneau de détail
src-tauri/src/          Backend (Rust)
  lib.rs                Démarrage, état partagé, protocole thumb:// pour les miniatures
  commands.rs           Commandes appelées par l'interface
  scan.rs               Scan incrémental et analyse en parallèle
  media.rs              Formats, EXIF, génération des miniatures
  db.rs                 Schéma et requêtes SQLite
docs/PLAN.md            Plan du projet
```

## Où sont les données

Tout est stocké dans le dossier de données de l'application (sur macOS : `~/Library/Application Support/app.tamis.desktop/`) :

- `tamis.sqlite` : l'index (dossiers suivis, photos, métadonnées)
- `thumbnails/` : les miniatures

Les photos d'origine sont uniquement **lues**. Retirer un dossier de la bibliothèque ne supprime aucun fichier.
