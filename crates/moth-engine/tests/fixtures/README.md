# Local TLS fixtures

These public test-only credentials authenticate the loopback protocol fixtures.
They are not production credentials or a system trust anchor. Only Rust test
code includes them. The fixture trusts the exact self-signed certificate and
still checks `protocol.fixture.moth.invalid`. Never install it in the OS trust store.

See the [engine checks](../../../../docs/ENGINES.md) for what these tests cover.

## Локальные тесты TLS

В этой папке находятся общедоступные тестовые ключи для локальных проверок.
Они не предназначены для реальных серверов. Тесты доверяют только указанному
самоподписанному сертификату и проверяют имя `protocol.fixture.moth.invalid`.
Не устанавливайте этот сертификат в системное хранилище.
