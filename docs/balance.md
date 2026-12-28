# Watch a Solana devnet balance

Build with `cargo build --offline --locked --features adapter-balance --bin foxforge-balance`. Only the explicit `--live` command issues a request. Use a dedicated devnet **public address**. The address is visible to the shared RPC endpoint. Keep seed material, wallet files and signing keys away from this command.

```sh
printf '%s\n' "$address" | foxforge-balance --live finalized
```

Use the public `address` field from the optional wallet or another public account. Rust checks that the Base58 text is a canonical encoding of 32 bytes. This validates the [address format](https://solana.com/docs/core/accounts/account-structure). A private 32-byte value encoded the same way cannot be distinguished from an address. Only pipe a known public identifier.

Choose `confirmed` or `finalized`. The adapter posts a single [getBalance](https://solana.com/docs/rpc/http/getbalance) request to the fixed [devnet endpoint](https://solana.com/docs/references/clusters) over HTTPS using a trusted `/usr/bin/curl`. An explicit `FOXFORGE_SOLANA_CURL` overrides that executable with an absolute trusted path. The command clears the child environment and disables configuration files, proxies and redirects. It accepts only a complete HTTP 200 JSON success envelope with matching request ID, slot and unsigned 64-bit balance.

Success returns the cluster, requested commitment, slot and lamports. Both integers are decimal strings so JSON clients retain all 64 bits. Zero is valid. The result omits the address and carries `authorized=false`. A response is one provider's observation. It cannot prove ownership or authorize spending. Devnet can reset and has no real token value. No transfer, signing, airdrop or mainnet command exists.

Invalid addresses, rejected responses, rate limits and transport failures exit 64 with no balance. The client makes no automatic retries. Run `python3 -IB tests/balance-adapter.py ./target/debug/foxforge-balance` to check the entire request and synthetic responses against a local transport double. Tests do not contact devnet.
