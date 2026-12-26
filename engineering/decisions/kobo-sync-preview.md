# Kobo native sync preview

Komga makes library content available through Kobo's native library API as entitlements, with metadata and a file URL. Parallax's preview tests this part of the protocol using the existing library export and KEPUB converter. It freezes up to 32 selected EPUBs with a 256 MiB batch limit in one temporary directory and binds to an ephemeral IPv4 loopback port. It neither changes a Kobo's configuration nor records a successful device transfer.

## Exercise it with a mock client

Use a test library that already contains an EPUB. Run the hidden development command with the selected library ID, and copy the local URL it prints. The optional collection applies only to the selected books.

```sh
cargo run -p parallax-cli -- library --library /path/to/test-library kobo-sync-preview 1 --collection "Preview books"
```

In another terminal, set `endpoint` to the printed URL. The first request returns one `NewEntitlement` per book and, when requested, a `NewTag` linking the same revisions. Fetch a book's metadata and use its returned file URL to download the staged KEPUB.

```sh
curl -i "$endpoint/v1/library/sync"
curl "$endpoint/v1/library/<revision-id>/metadata"
curl -o preview.kepub.epub "$endpoint/v1/books/<revision-id>/file/epub"
```

A repeated initial request returns the same IDs and metadata. Send the returned `X-Kobo-SyncToken` in the next request to get an empty batch. Session URLs and protocol IDs expire together when the program stops. The command listens for five minutes by default. Pass `--seconds` to change that window. An active download can finish after the window closes.

## Protocol and firmware boundaries

The route and payload shapes follow Komga's initial sync and book response code and its entitlement, metadata, and collection DTOs. The MIT license notice is retained in the core crate. [Initial sync and token handling](https://github.com/gotson/komga/blob/7d089308e120b39adcb6aca1a50f19bb41494a76/komga/src/main/kotlin/org/gotson/komga/interfaces/api/kobo/KoboController.kt#L430-L512) · [KEPUB download](https://github.com/gotson/komga/blob/7d089308e120b39adcb6aca1a50f19bb41494a76/komga/src/main/kotlin/org/gotson/komga/interfaces/api/kobo/KoboController.kt#L650-L714) · [DTOs](https://github.com/gotson/komga/tree/7d089308e120b39adcb6aca1a50f19bb41494a76/komga/src/main/kotlin/org/gotson/komga/interfaces/api/kobo/dto) · [MIT notice](../../crates/core/KOMGA-NOTICES)

A physical Kobo can send account credentials to its configured API endpoint. Komga also implements initialization resources, device authentication, and official store proxying. Those behaviors require authenticated-device and firmware testing before Parallax can offer a LAN endpoint or change the device's settings. Use the preview only from a mock client on the same computer. It rejects account credential headers and foreign sync tokens, and serves no reading state, store requests or device initialization resources. [Komga authentication and initialization](https://github.com/gotson/komga/blob/7d089308e120b39adcb6aca1a50f19bb41494a76/komga/src/main/kotlin/org/gotson/komga/interfaces/api/kobo/KoboController.kt#L115-L256) · [Komga Kobo setup](https://komga.org/docs/guides/kobo/)
