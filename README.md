# autoforward

リモートホストでリッスン中のポートを自動検知し、ローカルにフォワーディングする daemon。

SSH 経由で母艦に接続し、`localhost:3000` や `localhost:5173` など開発サーバーのポートを
クライアント Mac からそのままアクセスできるようにする。

## 使い方

```bash
# ビルド
cargo build --release

# 設定ファイルを配置
cp config.example.toml ~/.config/autoforward/config.toml
# host, filter 等を編集

# 起動
autoforward start

# 別ターミナルで確認
autoforward status

# 停止
autoforward stop
```

## 検知モード

### polling（デフォルト）
クライアント側のみで動作。SSH 経由で母艦の `lsof`（macOS）/ `ss`（Linux）を定期実行し、
ポート変化を検知してフォワーディングを動的に追加・削除する。

### agent（将来実装）
母艦に `autoforward-agent` を常駐させ、OS レベルのイベントでポート変化をリアルタイム検知。
SSH リバースチャネル経由でクライアントに即通知する。

## 設定

`~/.config/autoforward/config.toml` を参照。詳細は `config.example.toml` を参照。

## アーキテクチャ

```
crates/
├── autoforward-core/   # 共有型、設定、フィルタ
├── autoforward/        # クライアント daemon（メインバイナリ）
└── autoforward-agent/  # 母艦側エージェント（将来実装）
```

## 注意事項

- `russh` の API は変更が多いため、バージョンアップ時に `channel.into_stream()` 等の
  メソッドが変わっている可能性がある。コンパイルエラーが出たら crate のドキュメントを確認
- `check_server_key` は現在すべて許可している。本番運用時は known_hosts 検証を実装すること
