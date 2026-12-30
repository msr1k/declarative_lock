# TODO

## 現在の保証と限界

同じ管理器（clone を含む）では、要求した識別子をすべて予約できるまで、どれも予約せずに待つ。同一スレッドの追加宣言は拒否する。このため、宣言同士が一部の予約を保持したまま互いの残りを待つ循環が生じない。予約後は任意の順でロックでき、異なる型の資源にも同じ識別子で排他制御を適用できる。

既存 API では宣言を破棄すると `is_declared()` は false になり、新規の `lock()` は `NotDeclared` を返す。取得済みのロックは引き続き使用でき、最後のロックを解放するまで未使用の ID を含む宣言全体の予約が残る。宣言中または予約が残っている間、同一スレッドの再宣言は `AlreadyDeclared` を返す。Strict API の `lock(&declaration)` ではロックガードが宣言を借用するため、保持中に宣言を破棄できない。別の管理器や外部の待機を含む循環、待機順の公平性は保証の対象外。

## v0.2.0 の修正

- [x] 資源の Mutex が poison されて取得に失敗した場合も使用中の ID を解除する。同じ ID の正常な locker は取得でき、元の locker は再試行時も `LockFailed` を返す。回帰テストは `poisoned_locker_releases_id`。
- [x] 通常の解放時も取得失敗時と同じ処理で ID を削除する。異なる ID を順次取得・解放した後にエントリが残らないことを `released_ids_are_removed` で確認する。

## 現行の契約をテストと文書で明確にする

- [x] **複数資源の一括予約を検証する。** A の予約中に別スレッドが [B, A] を要求し、競合待ちに入ったことをテスト用の通知で確認する。その間も第三のスレッドが B を予約でき、両方の解放後には待機側が一括予約できることを確かめる。
- [x] **同じ ID を共有する異なる型の locker を検証する。** 一方を保持中は他方が AlreadyLocked になり、解放後は同じ宣言で他方を取得できることを確認する。
- [x] **並行テストで状態を直接確認する。** sleep と経過時間の上限に依存せず、チャネル等で取得と解放を同期する。タイムアウトはハング検出に限る。子スレッド終了後の解除は、親の is_declared() では子の登録を観測できないため、親が同じ ID を再宣言できることで確認する。
- [x] README、rustdoc、Cargo.toml の説明に保証範囲を明記する。README の import を declarative_lock に直し、具体的な初期値を使う。現在 ignore の rustdoc 例も修正し、cargo test --doc で使用例を実行する。
- [x] Cargo.toml の keyword を keywords に直し、現在の 6 件を [crates.io の上限](https://doc.rust-lang.org/cargo/reference/manifest.html#the-keywords-field)の 5 件以内に絞る。

## [#1](https://github.com/msr1k/declarative_lock/issues/1) 既存 API を維持し、Strict API を追加する

既存 API ではスレッドごとの宣言を暗黙に参照し、呼び出し先でも `locker.lock()` を使える。Strict API では `locker.lock(&declaration)` と明示し、宣言がロックより長く生きることをコンパイル時に保証する。

- [x] 明示的な宣言を使う型は `StrictDeclarativeLock`、`StrictDeclarativeLocker`、`StrictDeclarationGuard`、`StrictLockGuard` に統一する。
- [x] 予約・競合判定・解放の内部実装を共有し、公開 API は独立させる。型変換や内部の locker の公開を通じて、既存 API から Strict の資源を暗黙にロックできる経路を設けない。
- [x] Strict のロックガードが locker と宣言を共有借用するようにする。宣言の省略、両 API の宣言ガードの取り違え、ロック保持中の宣言破棄を `compile_fail` で検証する。
- [x] 同じ宣言で異なる ID を同時にロックでき、管理器の clone からの宣言も使えることを確認する。別管理器の宣言、未宣言の ID、異なる locker 間での同一 ID の二重取得は実行時に拒否する。
- [x] 既存 API のテストがそのまま通ることを確認し、README と rustdoc に両方式の使用例と静的・動的な保証の違いを記載する。

## 負荷が問題になったら

- [ ] 宣言中のスレッド数と要求 ID 数を変えて競合判定を計測する。各 ID についてスレッドごとの集合を走査するコストが支配的なら、ID から所有者を引く方式と比較する。
