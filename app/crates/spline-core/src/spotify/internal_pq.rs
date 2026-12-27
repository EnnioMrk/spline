//! Persisted-query operation table and request helpers for Spotify's internal
//! `api-partner.spotify.com` GraphQL endpoint.
//!
//! The hashes below belong to web-player build `1.3.16.2457.g754b8193fabf`
//! (captured 2026-12-24 in `app/docs/INTERNAL-API.md`). Spotify rotates the
//! hashes with new web-player builds. When a query returns
//! `PersistedQueryNotFound`, refresh the hash for that operation from the live
//! bundle; the error message names the operation.

use serde_json::{json, Value};

use crate::spotify::error::{SpotifyError, SpotifyResult};

/// One persisted-query operation. `fallback_names` lists older or alternate
/// `operationName` values that use the same hash and can be tried by lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PqOperation {
    pub name: &'static str,
    pub hash: &'static str,
    pub fallback_names: &'static [&'static str],
}

const FOLLOW_HASH: &str = "c00e0cb6c7766e7230fc256cf4fe07aec63b53d1160a323940fce7b664e95596";

/// All persisted-query hashes used by the internal API in one table.
pub const PERSISTED_QUERIES: &[PqOperation] = &[
    PqOperation {
        name: "browseAll",
        hash: "dbd8b55e09a58afc52eab438bc228ba28fd72ac2f2148c6c26354980e4579001",
        fallback_names: &[],
    },
    PqOperation {
        name: "browsePage",
        hash: "b59fec47e2f28e739e0932e3213132c4feea2d7b0c931872d7d636e83f9d4796",
        fallback_names: &[],
    },
    PqOperation {
        name: "browseSection",
        hash: "aedbffb7d84e1d6cad0f77800c8d5d1e489044dc269e9ffe445a55ee2a9b1247",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryArtistRelated",
        hash: "3d031d6cb22a2aa7c8d203d49b49df731f58b1e2799cc38d9876d58771aa66f3",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryArtistOverview",
        hash: "eafb1620d783ece118e72fbfede2b0064483e029d3c1aafafa1c2de0e25a89e7",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryArtistAboutModal",
        hash: "702e29a866e0b4b4fabdf974454512a2c32d93643b1969b7a3a0dd92084f05f6",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryArtistAppearsOn",
        hash: "9a4bb7a20d6720fe52d7b47bc001cfa91940ddf5e7113761460b4a288d18a4c1",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryArtistPlaylists",
        hash: "54f7e5a5a2af05b7dc98526df376a46c6b15c05440c8dfdc8f6cecb1a807eca7",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryArtistDiscoveredOn",
        hash: "71c2392e4cecf6b48b9ad1311ae08838cbdabcfd189c6bf0c66c2430b8dcfdb1",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryArtistFeaturing",
        hash: "20842d6d9d2d28ef945984b68cb927bb33edd00eab84a8da1667def21f1f2c54",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryArtistDiscographyAlbums",
        hash: "5e07d323febb57b4a56a42abbf781490e58764aa45feb6e3dc0591564fc56599",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryArtistRelatedVideos",
        hash: "7c391a047143eff8a698121b8b55e92cdc2c862f92870f10899bd3ed7d1a9f01",
        fallback_names: &[],
    },
    PqOperation {
        name: "libraryV3",
        hash: "83c39c86ce0bd2f045ba068154ef1bf7a75483951fa1c7f1bf28a77b9540f38c",
        fallback_names: &[],
    },
    PqOperation {
        name: "fetchLibraryTracks",
        hash: "087278b20b743578a6262c2b0b4bcd20d879c503cc359a2285baf083ef944240",
        fallback_names: &[],
    },
    PqOperation {
        name: "addToLibrary",
        hash: "896ebcb47815681340860d121cb5d494e157e2a78d3950385cd54e0393c67148",
        fallback_names: &["removeFromLibrary", "pinLibraryItem", "unpinLibraryItem"],
    },
    PqOperation {
        name: "removeFromLibrary",
        hash: "896ebcb47815681340860d121cb5d494e157e2a78d3950385cd54e0393c67148",
        fallback_names: &["addToLibrary", "pinLibraryItem", "unpinLibraryItem"],
    },
    PqOperation {
        name: "addToPlaylist",
        hash: "b907ad6b088d5bf7680fa81198996d58398c2d55dfcdf59fcc959e0be98a418a",
        fallback_names: &["removeFromPlaylist", "moveItemsInPlaylist"],
    },
    PqOperation {
        name: "removeFromPlaylist",
        hash: "b907ad6b088d5bf7680fa81198996d58398c2d55dfcdf59fcc959e0be98a418a",
        fallback_names: &["addToPlaylist", "moveItemsInPlaylist"],
    },
    PqOperation {
        name: "moveItemsInPlaylist",
        hash: "b907ad6b088d5bf7680fa81198996d58398c2d55dfcdf59fcc959e0be98a418a",
        fallback_names: &["addToPlaylist", "removeFromPlaylist"],
    },
    PqOperation {
        name: "getAlbum",
        hash: "0b6ce3511e1b02e4a40fa95440f992acbe85080eb308af9194322d708fc1914f",
        fallback_names: &["queryAlbumTracks"],
    },
    PqOperation {
        name: "getAudiobooksMetadata",
        hash: "06e0153b0545399f39587312180889f8008071dfd60156bf0ed81a925c06a232",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryAlbumTracks",
        hash: "0b6ce3511e1b02e4a40fa95440f992acbe85080eb308af9194322d708fc1914f",
        fallback_names: &["getAlbum"],
    },
    PqOperation {
        name: "queryBookChapters",
        hash: "8f342d1c624755901657fa65cbb80dd3bacbcca2f6d802f570ae3269d59a403e",
        fallback_names: &[],
    },
    PqOperation {
        name: "getEpisodeOrChapter",
        hash: "ba44ed60ac53e1dee63e6a9afd961ed14ecfd222fe5a1c0d8864172be1508266",
        fallback_names: &[],
    },
    PqOperation {
        name: "recents",
        hash: "94be830be40f0f3759ef83a4ea6e4dd1bef1f6108f7502c11ee1fa7fb1bb1658",
        fallback_names: &[],
    },
    PqOperation {
        name: "fetchEntitiesForRecentlyPlayed",
        hash: "cf5d2e94ffd82788470788ae1f6090cc3e9e774fb8fd383580634c6e6f50f7be",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryShowMetadataV2",
        hash: "7bf63b90dd8f0390e0973bf9ad40ee340732153ee45d942d251183aaa35d4714",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryPodcastEpisodes",
        hash: "3539d746cf882f3909660de40b4ef472b3f5893a0761d617c282541de5d412c5",
        fallback_names: &[],
    },
    PqOperation {
        name: "changeAttributes",
        hash: "c51f514c143b5a4ff830bb2e85c3bef7441814ae4e3392a671f476c903c487ac",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryArtistMinimal",
        hash: "53d3f76582c49ad0a05dc685955f20dc2a5f2209b192e5446e5e4e623ce23a48",
        fallback_names: &[],
    },
    PqOperation {
        name: "ArtistConcerts",
        hash: "ef53c43b865496b9890b7167eab1dc614a8949ef9451b3c41184ea888de8bd2b",
        fallback_names: &["queryArtistConcerts"],
    },
    PqOperation {
        name: "queryTrackCreditsGroupedModal",
        hash: "c5ac6204bd7548b8c191923166af82bd119ae3ac6d775354d56ed0dbe54bba3d",
        fallback_names: &[],
    },
    PqOperation {
        name: "getTrack",
        hash: "e7b1bf4e95cb3d733d48b442f93006e9712fd504e8b88d7a82e6e3bac9306a6b",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryAlbumMerch",
        hash: "3ef44ed6f17be67299538fe77faffab4075aeaf9e1085f10fc835592266711b5",
        fallback_names: &[],
    },
    PqOperation {
        name: "trackPreview",
        hash: "fc26ffc7a1a4f93bd4c2d705649f7dba1de34005b3dc2915549847a9959405d8",
        fallback_names: &[],
    },
    PqOperation {
        name: "canvas",
        hash: "575138ab27cd5c1b3e54da54d0a7cc8d85485402de26340c2145f0f6bb5e7a9f",
        fallback_names: &[],
    },
    PqOperation {
        name: "searchDesktop",
        hash: "dd4baf2c2759133c5422531bda654eadd8363589991778e0496abb8b9d9a40bc",
        fallback_names: &[],
    },
    PqOperation {
        name: "searchUsers",
        hash: "8f358dd82e62f61dd4ceaa9f8cd0889e644c9b707f1b724fbfb356a757cb7e5a",
        fallback_names: &[],
    },
    PqOperation {
        name: "searchGenres",
        hash: "9e1c0e056c46239dd1956ea915b988913c87c04ce3dadccdb537774490266f46",
        fallback_names: &[],
    },
    PqOperation {
        name: "searchAlbums",
        hash: "202cb3305e31e5a0767ba7925f28bd728cf8f8b0217e6da43909056071cd70e9",
        fallback_names: &[],
    },
    PqOperation {
        name: "fetchPlaylist",
        hash: "5c94045b048151be305a86df3e5c339309cbe07082e2f7975dbf14b055b06e6b",
        fallback_names: &[],
    },
    PqOperation {
        name: "home",
        hash: "b15801631eddd11480e2ffff75f2e7e68678c3f2fa4e9893829ee6b7dff1ff0b",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryNpvArtist",
        hash: "79984b3f170e702f3bcb165fd9a615909969bf765c16d5cbed2a85ee8cc5abfa",
        fallback_names: &[],
    },
    PqOperation {
        name: "npvV2TrackSupplementalSections",
        hash: "c6872e5de609e2ef41dac4d652de4f4b89a372dfbedb147d675043fb2c34d065",
        fallback_names: &[],
    },
    PqOperation {
        name: "npvPageContent",
        hash: "6e58365b05723c3f917b0df611cbd11dae31d36cc3e71a8dd73d72300b663b46",
        fallback_names: &[],
    },
    PqOperation {
        name: "profileAttributes",
        hash: "08ffb4730af3746e04a8301396f20875dbbce10c75243803091a9274eacc8ac0",
        fallback_names: &[],
    },
    PqOperation {
        name: "accountAttributes",
        hash: "01805c22bd969e0b50158df8de742772f9f6b8c8dc8fd3ba874431f153acec0c",
        fallback_names: &[],
    },
    PqOperation {
        name: "userTopContent",
        hash: "61b7353d3625780022dbc63d459eb64cd609e7e5e2a820f9160d65030efe2e15",
        fallback_names: &[],
    },
    PqOperation {
        name: "followUsers",
        hash: FOLLOW_HASH,
        fallback_names: &["unfollowUsers", "isFollowingUsers"],
    },
    PqOperation {
        name: "unfollowUsers",
        hash: FOLLOW_HASH,
        fallback_names: &["followUsers", "isFollowingUsers"],
    },
    PqOperation {
        name: "isFollowingUsers",
        hash: FOLLOW_HASH,
        fallback_names: &["followUsers", "unfollowUsers"],
    },
    PqOperation {
        name: "userAccountId",
        hash: "c56c2b33c2ded49960530771844ed482ffc1518169fb3d0dda91ac1608b019e2",
        fallback_names: &[],
    },
    PqOperation {
        name: "queryWhatsNewFeed",
        hash: "d889c8c936ab192af8ced595427f5ba2acdf63478fdc0a181c8d477f8322630e",
        fallback_names: &[],
    },
    PqOperation {
        name: "similarAlbumsBasedOnThisTrack",
        hash: "1d1f93a737498adca2c892c73af87fc0b052afe4e1a33c989540c32413dfae17",
        fallback_names: &[],
    },
    PqOperation {
        name: "internalLinkRecommenderTrack",
        hash: "642923b2e705fceb9984697c1620fecd42615fd8b116b8a9faf2786b389d3e4a",
        fallback_names: &[],
    },
];

/// Find an operation by primary name or fallback name.
#[must_use]
pub fn lookup_operation(name: &str) -> Option<&'static PqOperation> {
    PERSISTED_QUERIES
        .iter()
        .find(|op| op.name == name || op.fallback_names.contains(&name))
}

/// Return the operation entry or a clear error that names the missing entry.
pub fn require_operation(name: &str) -> SpotifyResult<&'static PqOperation> {
    lookup_operation(name).ok_or_else(|| {
        SpotifyError::Unsupported(format!(
            "internal persisted query `{name}` is not in the operation table"
        ))
    })
}

/// Build the persisted-query request body:
/// `{"variables":...,"operationName":...,"extensions":{"persistedQuery":{"version":1,"sha256Hash":"..."}}}`.
#[must_use]
pub fn persisted_query_body(operation_name: &str, hash: &str, variables: &Value) -> Value {
    json!({
        "variables": variables,
        "operationName": operation_name,
        "extensions": {
            "persistedQuery": {
                "version": 1,
                "sha256Hash": hash,
            }
        }
    })
}

/// True when a GraphQL error payload reports a stale persisted-query hash.
#[must_use]
pub fn is_persisted_query_not_found(value: &Value) -> bool {
    let errors = value
        .get("errors")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if errors.is_empty() {
        return false;
    }
    errors.iter().any(|err| {
        let message = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let code = err
            .get("extensions")
            .and_then(|ext| ext.get("code"))
            .or_else(|| err.get("code"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        code.contains("persistedquerynotfound")
            || message.contains("persistedquerynotfound")
            || message.contains("persisted query not found")
            || message.contains("persisted query not registered")
    })
}

/// Convert a GraphQL `errors` array into a readable message.
#[must_use]
pub fn graphql_error_message(value: &Value) -> Option<String> {
    let errors = value.get("errors")?.as_array()?;
    if errors.is_empty() {
        return None;
    }
    let joined = errors
        .iter()
        .filter_map(|err| err.get("message").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("; ");
    if joined.is_empty() {
        None
    } else {
        Some(joined)
    }
}

/// Return an error when the GraphQL payload only carries errors (or an auth error).
pub fn check_graphql_errors(operation: &str, value: &Value) -> SpotifyResult<()> {
    if is_persisted_query_not_found(value) {
        return Err(SpotifyError::Api {
            status: 400,
            message: format!(
                "Spotify rotated the persisted query hash for `{operation}` (PersistedQueryNotFound). \
                 Refresh the web-player bundle hashes in spotify/internal_pq.rs."
            ),
        });
    }
    if let Some(message) = graphql_error_message(value) {
        return Err(SpotifyError::Api {
            status: 200,
            message: format!("{operation}: {message}"),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_contains_phase_one_operations() {
        for name in [
            "browseAll",
            "browsePage",
            "browseSection",
            "queryArtistRelated",
            "queryTrackCreditsGroupedModal",
            "searchUsers",
            "searchDesktop",
            "queryNpvArtist",
            "npvV2TrackSupplementalSections",
            "queryArtistAboutModal",
            "profileAttributes",
            "accountAttributes",
            "followUsers",
            "unfollowUsers",
            "isFollowingUsers",
        ] {
            let op = lookup_operation(name).unwrap_or_else(|| panic!("missing {name}"));
            assert_eq!(op.hash.len(), 64, "hash length for {name}");
            assert!(op.hash.chars().all(|c| c.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn fallback_names_resolve_and_are_real_names() {
        let op = lookup_operation("queryArtistConcerts").expect("fallback name resolves");
        assert_eq!(op.name, "ArtistConcerts");
        for entry in PERSISTED_QUERIES {
            for name in entry.fallback_names {
                assert!(
                    !name.contains('-'),
                    "fallback name {name} must be a valid operation"
                );
                assert!(lookup_operation(name).is_some());
            }
        }
    }

    #[test]
    fn request_body_shape_matches_spec() {
        let op = require_operation("browseAll").unwrap();
        let body = persisted_query_body(op.name, op.hash, &json!({"uri": "spotify:page:x"}));
        assert_eq!(body["operationName"], "browseAll");
        assert_eq!(body["variables"]["uri"], "spotify:page:x");
        assert_eq!(body["extensions"]["persistedQuery"]["version"], 1);
        assert_eq!(body["extensions"]["persistedQuery"]["sha256Hash"], op.hash);
    }

    #[test]
    fn detects_persisted_query_not_found_and_other_gql_errors() {
        let stale = json!({
            "errors": [{"message": "PersistedQueryNotFound", "extensions": {"code": "PERSISTED_QUERY_NOT_FOUND"}}]
        });
        assert!(is_persisted_query_not_found(&stale));
        let err = check_graphql_errors("browseAll", &stale).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("browseAll"));
        assert!(text.contains("internal_pq.rs"));

        let auth = json!({
            "data": {"me": null},
            "errors": [{"message": "Exception while fetching data (/me) : User is not authorized"}]
        });
        assert!(!is_persisted_query_not_found(&auth));
        let err = check_graphql_errors("profileAttributes", &auth).unwrap_err();
        assert!(err.to_string().contains("User is not authorized"));

        assert!(check_graphql_errors("searchUsers", &json!({"data": {"ok": true}})).is_ok());
    }
}
