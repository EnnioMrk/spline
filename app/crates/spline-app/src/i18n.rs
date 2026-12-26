//! Minimal UI copy translations for the six languages listed in settings.
//!
//! Only key chrome labels are translated. Track, playlist, artist and bio
//! strings come from the backend and stay as delivered.

/// Translate using a `&'static str` key and return either the translation or
/// the original key. `en` and unknown keys return the key unchanged.
#[must_use]
pub fn t(lang: &str, key: &'static str) -> &'static str {
    if lang == "en" {
        return key;
    }
    for &(l, en, local) in TABLE {
        if l == lang && en == key {
            return local;
        }
    }
    key
}

pub type Row = (&'static str, &'static str, &'static str);

pub const TABLE: &[Row] = &[
    // Navigation and shell.
    ("es", "Home", "Inicio"),
    ("es", "Search", "Buscar"),
    ("es", "Library", "Biblioteca"),
    ("es", "Sign out", "Cerrar sesión"),
    ("es", "Settings", "Ajustes"),
    ("es", "Queue", "Cola"),
    ("es", "Profile", "Perfil"),
    ("es", "Account", "Cuenta"),
    ("es", "Appearance", "Apariencia"),
    ("es", "Playback", "Reproducción"),
    ("es", "Shortcuts", "Atajos"),
    ("es", "Diagnostics", "Diagnósticos"),
    ("es", "About", "Acerca de"),
    ("es", "Reset preferences", "Restablecer preferencias"),
    ("es", "Play", "Reproducir"),
    ("es", "Pause", "Pausa"),
    ("es", "Play all", "Reproducir todo"),
    ("es", "Shuffle", "Aleatorio"),
    ("es", "Add to queue", "Añadir a la cola"),
    ("es", "Save", "Guardar"),
    ("es", "More", "Más"),
    ("es", "Search in playlist", "Buscar en la lista"),
    ("es", "Search in album", "Buscar en el álbum"),
    ("es", "Search library", "Buscar en la biblioteca"),
    ("es", "Search settings", "Buscar ajustes"),
    ("es", "Your Mixes", "Tus mezclas"),
    ("es", "Local Files", "Archivos locales"),
    ("es", "From this computer", "De este equipo"),
    ("es", "All", "Todo"),
    ("es", "Playlists", "Listas"),
    ("es", "Albums", "Álbumes"),
    ("es", "Artists", "Artistas"),
    ("es", "Create playlist", "Crear lista"),
    ("es", "Cancel", "Cancelar"),
    ("es", "Create", "Crear"),
    ("es", "Close", "Cerrar"),
    // German.
    ("de", "Home", "Start"),
    ("de", "Search", "Suchen"),
    ("de", "Library", "Bibliothek"),
    ("de", "Sign out", "Abmelden"),
    ("de", "Settings", "Einstellungen"),
    ("de", "Queue", "Warteschlange"),
    ("de", "Profile", "Profil"),
    ("de", "Account", "Konto"),
    ("de", "Appearance", "Darstellung"),
    ("de", "Playback", "Wiedergabe"),
    ("de", "Shortcuts", "Tastenkürzel"),
    ("de", "Diagnostics", "Diagnose"),
    ("de", "About", "Über"),
    ("de", "Reset preferences", "Einstellungen zurücksetzen"),
    ("de", "Play", "Abspielen"),
    ("de", "Play all", "Alle abspielen"),
    ("de", "Shuffle", "Zufall"),
    ("de", "Add to queue", "Zur Warteschlange"),
    ("de", "Save", "Speichern"),
    ("de", "More", "Mehr"),
    ("de", "Search in playlist", "In Playlist suchen"),
    ("de", "Search in album", "Im Album suchen"),
    ("de", "Search library", "Bibliothek durchsuchen"),
    ("de", "Search settings", "Einstellungen durchsuchen"),
    ("de", "Your Mixes", "Deine Mixes"),
    ("de", "Local Files", "Lokale Dateien"),
    ("de", "From this computer", "Von diesem Computer"),
    ("de", "All", "Alle"),
    ("de", "Playlists", "Playlists"),
    ("de", "Albums", "Alben"),
    ("de", "Artists", "Interpreten"),
    ("de", "Create playlist", "Playlist erstellen"),
    ("de", "Cancel", "Abbrechen"),
    ("de", "Create", "Erstellen"),
    ("de", "Close", "Schließen"),
    // French.
    ("fr", "Home", "Accueil"),
    ("fr", "Search", "Rechercher"),
    ("fr", "Library", "Bibliothèque"),
    ("fr", "Sign out", "Se déconnecter"),
    ("fr", "Settings", "Paramètres"),
    ("fr", "Queue", "File d'attente"),
    ("fr", "Profile", "Profil"),
    ("fr", "Account", "Compte"),
    ("fr", "Appearance", "Apparence"),
    ("fr", "Playback", "Lecture"),
    ("fr", "Shortcuts", "Raccourcis"),
    ("fr", "Diagnostics", "Diagnostics"),
    ("fr", "About", "À propos"),
    ("fr", "Reset preferences", "Réinitialiser les préférences"),
    ("fr", "Play", "Lire"),
    ("fr", "Pause", "Pause"),
    ("fr", "Play all", "Tout lire"),
    ("fr", "Shuffle", "Aléatoire"),
    ("fr", "Add to queue", "Ajouter à la file"),
    ("fr", "Save", "Enregistrer"),
    ("fr", "More", "Plus"),
    ("fr", "Search in playlist", "Rechercher dans la playlist"),
    ("fr", "Search in album", "Rechercher dans l'album"),
    ("fr", "Search library", "Rechercher dans la bibliothèque"),
    ("fr", "Search settings", "Rechercher des paramètres"),
    ("fr", "Your Mixes", "Vos mix"),
    ("fr", "Local Files", "Fichiers locaux"),
    ("fr", "From this computer", "De cet ordinateur"),
    ("fr", "All", "Tout"),
    ("fr", "Playlists", "Playlists"),
    ("fr", "Albums", "Albums"),
    ("fr", "Artists", "Artistes"),
    ("fr", "Create playlist", "Créer une playlist"),
    ("fr", "Cancel", "Annuler"),
    ("fr", "Create", "Créer"),
    ("fr", "Close", "Fermer"),
    // Japanese.
    ("ja", "Home", "ホーム"),
    ("ja", "Search", "検索"),
    ("ja", "Library", "ライブラリ"),
    ("ja", "Sign out", "サインアウト"),
    ("ja", "Settings", "設定"),
    ("ja", "Queue", "キュー"),
    ("ja", "Profile", "プロフィール"),
    ("ja", "Account", "アカウント"),
    ("ja", "Appearance", "外観"),
    ("ja", "Playback", "再生"),
    ("ja", "Shortcuts", "ショートカット"),
    ("ja", "Diagnostics", "診断"),
    ("ja", "About", "このアプリについて"),
    ("ja", "Reset preferences", "環境設定をリセット"),
    ("ja", "Play", "再生"),
    ("ja", "Pause", "一時停止"),
    ("ja", "Play all", "すべて再生"),
    ("ja", "Shuffle", "シャッフル"),
    ("ja", "Add to queue", "キューに追加"),
    ("ja", "Save", "保存"),
    ("ja", "More", "その他"),
    ("ja", "Search in playlist", "プレイリストを検索"),
    ("ja", "Search in album", "アルバムを検索"),
    ("ja", "Search library", "ライブラリを検索"),
    ("ja", "Search settings", "設定を検索"),
    ("ja", "Your Mixes", "あなたのミックス"),
    ("ja", "Local Files", "ローカルファイル"),
    ("ja", "From this computer", "このコンピューターから"),
    ("ja", "All", "すべて"),
    ("ja", "Playlists", "プレイリスト"),
    ("ja", "Albums", "アルバム"),
    ("ja", "Artists", "アーティスト"),
    ("ja", "Create playlist", "プレイリストを作成"),
    ("ja", "Cancel", "キャンセル"),
    ("ja", "Create", "作成"),
    ("ja", "Close", "閉じる"),
    // Ukrainian.
    ("uk", "Home", "Головна"),
    ("uk", "Search", "Пошук"),
    ("uk", "Library", "Медіатека"),
    ("uk", "Sign out", "Вийти"),
    ("uk", "Settings", "Налаштування"),
    ("uk", "Queue", "Черга"),
    ("uk", "Profile", "Профіль"),
    ("uk", "Account", "Обліковий запис"),
    ("uk", "Appearance", "Вигляд"),
    ("uk", "Playback", "Відтворення"),
    ("uk", "Shortcuts", "Сполучення клавіш"),
    ("uk", "Diagnostics", "Діагностика"),
    ("uk", "About", "Про застосунок"),
    ("uk", "Reset preferences", "Скинути налаштування"),
    ("uk", "Play", "Відтворити"),
    ("uk", "Pause", "Пауза"),
    ("uk", "Play all", "Відтворити все"),
    ("uk", "Shuffle", "Перемішати"),
    ("uk", "Add to queue", "Додати до черги"),
    ("uk", "Save", "Зберегти"),
    ("uk", "More", "Більше"),
    ("uk", "Search in playlist", "Пошук у плейлісті"),
    ("uk", "Search in album", "Пошук в альбомі"),
    ("uk", "Search library", "Пошук у медіатеці"),
    ("uk", "Search settings", "Пошук налаштувань"),
    ("uk", "Your Mixes", "Ваші мікси"),
    ("uk", "Local Files", "Локальні файли"),
    ("uk", "From this computer", "З цього комп'ютера"),
    ("uk", "All", "Усе"),
    ("uk", "Playlists", "Плейлісти"),
    ("uk", "Albums", "Альбоми"),
    ("uk", "Artists", "Виконавці"),
    ("uk", "Create playlist", "Створити плейліст"),
    ("uk", "Cancel", "Скасувати"),
    ("uk", "Create", "Створити"),
    ("uk", "Close", "Закрити"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_language_translates_core_labels() {
        for lang in ["es", "de", "fr", "ja", "uk"] {
            for key in [
                "Home", "Search", "Library", "Settings", "Play all", "Create",
            ] {
                let got = t(lang, key);
                assert_ne!(got, key, "{lang} should translate {key}");
                assert_ne!(got.len(), 0);
            }
        }
    }

    #[test]
    fn english_and_unknown_keys_fall_back_to_source() {
        assert_eq!(t("en", "Home"), "Home");
        assert_eq!(t("es", "Not a real key"), "Not a real key");
        assert_eq!(t("xx", "Home"), "Home");
    }

    #[test]
    fn table_has_no_duplicate_or_empty_entries() {
        let mut seen = std::collections::BTreeSet::new();
        for &(lang, en, local) in TABLE {
            assert!(!en.is_empty() && !local.is_empty());
            assert!(seen.insert((lang, en)), "duplicate {lang} {en}");
        }
    }
}
