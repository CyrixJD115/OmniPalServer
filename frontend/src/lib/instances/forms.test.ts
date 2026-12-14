import { test } from 'node:test';
import assert from 'node:assert/strict';
import { normalizePort, portSpec } from './forms.ts';

test('editor port lines normalize to the server spelling', () => {
  assert.equal(normalizePort('17993'), '17993:17993/tcp');
  assert.equal(normalizePort(' 17994 : 17993 '), '17994:17993/tcp');
  assert.equal(normalizePort('25575/UDP'), '25575:25575/udp');
  // Junk passes through untouched for the server to refuse with a reason.
  assert.equal(normalizePort(' 17993/sctp '), '17993/sctp');
});

test('server ports render as the same lines, so an untouched list is unchanged', () => {
  assert.equal(portSpec({ host: 17992, container: 17992, proto: 'tcp' }), '17992:17992/tcp');
  assert.equal(portSpec({ host: 17994, container: 17993, proto: 'tcp' }), '17994:17993/tcp');
  // container 0/absent means "same as host"; proto absent means tcp.
  assert.equal(portSpec({ host: 17993, container: 0 }), '17993:17993/tcp');
  for (const line of ['17993', '17994:17993', '25575/udp']) {
    assert.equal(portSpec(parse(normalizePort(line))), normalizePort(line));
  }
});

function parse(spec: string) {
  const [ports, proto] = spec.split('/');
  const [host, container] = ports.split(':').map(Number);
  return { host, container, proto: proto as 'tcp' | 'udp' };
}
