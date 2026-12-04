#!/bin/sh
# Run from repository root with an approved local private IPv4 address.
set -eu
umask 077
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/host" "$tmp/client"
ip=${STREAM_IO_TEST_IP:?set STREAM_IO_TEST_IP to an approved local private IPv4 address}
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj '/CN=Disposable Test CA' -keyout "$tmp/ca.key" -out "$tmp/ca.pem" >/dev/null 2>&1
openssl x509 -in "$tmp/ca.pem" -outform DER -out "$tmp/root.der"
for role in host client; do
  openssl req -newkey rsa:2048 -nodes -subj "/CN=$role" -keyout "$tmp/$role.key" -out "$tmp/$role.csr" >/dev/null 2>&1
  if [ "$role" = host ]; then usage=serverAuth; else usage=clientAuth; fi
  printf 'basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=%s\nsubjectAltName=IP:%s\n' "$usage" "$ip" > "$tmp/$role.ext"
  openssl x509 -req -in "$tmp/$role.csr" -CA "$tmp/ca.pem" -CAkey "$tmp/ca.key" -CAcreateserial -days 1 -extfile "$tmp/$role.ext" -out "$tmp/$role.pem" >/dev/null 2>&1
  openssl x509 -in "$tmp/$role.pem" -outform DER -out "$tmp/$role/identity.der"
  openssl pkcs8 -topk8 -nocrypt -in "$tmp/$role.key" -outform DER -out "$tmp/$role/identity-key.der"
  cp "$tmp/root.der" "$tmp/$role/root.der"
  printf '%s:34951\n' "$ip" > "$tmp/$role/host-address.txt"
  printf '%s\n' "$ip" > "$tmp/$role/client-ip.txt"
done
cp "$tmp/host/identity.der" "$tmp/client/peer.der"
cp "$tmp/client/identity.der" "$tmp/host/peer.der"
cp -r "$tmp/host" "$tmp/bad-host"
cp "$tmp/root.der" "$tmp/bad-host/peer.der"
cp -r "$tmp/client" "$tmp/bad-client"
cp "$tmp/root.der" "$tmp/bad-client/peer.der"
STREAM_IO_TEST_BAD_HOST="$tmp/bad-host" STREAM_IO_TEST_BAD_CLIENT="$tmp/bad-client" STREAM_IO_TEST_HOST="$tmp/host" STREAM_IO_TEST_CLIENT="$tmp/client" cargo test --offline --locked --manifest-path prototypes/lan-video-contract/native-session/Cargo.toml --test owned_pair -- --ignored --nocapture --test-threads=1
