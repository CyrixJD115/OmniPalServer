import { test } from 'node:test';
import assert from 'node:assert/strict';
import { duplicatePorts, hostPortOf, portForwardNote, securityWarning, widenedServices } from './exposure.ts';

test('only widening REST/RCON needs the acknowledgement', () => {
  const base = { rest: 'internal' as const, rcon: 'internal' as const, bindIp: '' };
  assert.deepEqual(widenedServices(base, { ...base, rest: 'local' }), ['REST API']);
  assert.deepEqual(widenedServices({ ...base, rest: 'public' }, { ...base, rest: 'local' }), []);
  assert.deepEqual(widenedServices(base, base), []);
  // Public on a different bind IP reaches somewhere new.
  assert.deepEqual(
    widenedServices({ ...base, rcon: 'public', bindIp: '100.64.0.5' }, { ...base, rcon: 'public', bindIp: '' }),
    ['RCON'],
  );
});

test('warnings name the services and the sysadmin route', () => {
  assert.match(securityWarning(['REST API', 'RCON']), /REST API and RCON.*run any admin command/);
  assert.doesNotMatch(securityWarning(['REST API']), /run any admin command/);
  assert.match(portForwardNote('game 8211/udp'), /system administrator/);
});

test('host ports parse and collide only on the same protocol', () => {
  assert.equal(hostPortOf(''), 0);
  assert.equal(hostPortOf('18212'), 18212);
  assert.equal(hostPortOf(70000), 0);
  const entries = [
    { label: 'game', port: 8211, proto: 'udp' as const, published: true },
    { label: 'REST API', port: 8211, proto: 'tcp' as const, published: true },
  ];
  assert.equal(duplicatePorts(entries), null);
  assert.match(
    duplicatePorts([...entries, { label: 'RCON', port: 8211, proto: 'tcp' as const, published: true }]) ?? '',
    /REST API and RCON/,
  );
  // Unpublished ports hold nothing on the host.
  assert.equal(duplicatePorts([...entries, { label: 'RCON', port: 8211, proto: 'tcp' as const, published: false }]), null);
});
