// Run only in the protected release environment, outside the Windows build.
import {createHash, createPrivateKey, createPublicKey, sign, verify} from 'node:crypto';
import {readFileSync, writeFileSync} from 'node:fs';
import assert from 'node:assert/strict';

const {VERSION, EXPECTED, SIGNING_KEY} = process.env;
assert.match(VERSION, /^(0|[1-9]\d{0,4})(\.(0|[1-9]\d{0,4})){2}$/);
assert(VERSION.split('.').every(n => Number(n) <= 65535));
const name = 'Xach-Setup-x64.exe';
const bytes = readFileSync('dist/' + name);
assert(bytes.length > 1024 && bytes.length <= 64 * 1024 * 1024);
assert.equal(bytes.toString('ascii', 0, 2), 'MZ');
const digest = createHash('sha256').update(bytes).digest('hex');
assert.equal(digest, EXPECTED);
const key = createPrivateKey({key: Buffer.from(SIGNING_KEY, 'base64'), type: 'pkcs8', format: 'der'});
assert.equal(key.asymmetricKeyType, 'ed25519');
const pub = createPublicKey(key);
const pin = readFileSync('desktop/update.pub', 'ascii').trim();
assert.equal(Buffer.from(pub.export({format: 'jwk'}).x, 'base64url').toString('hex'), pin);
const message = Buffer.from('Xach-Windows-x64-v1 ' + VERSION + ' ' + digest);
const sig = sign(null, message, key);
assert(verify(null, message, pub, sig));
writeFileSync('dist/update.txt', message + '\n' + sig.toString('hex') + '\n');
writeFileSync('dist/SHA256SUMS.txt', digest + '  ' + name + '\n');
