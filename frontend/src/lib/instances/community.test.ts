/**
 * Unit tests for the community-listing exposure check, run with Node's
 * built-in test runner:
 *
 *   npm test
 *
 * Mirrors the backend's `is_private` (backend/omnipal-server/src/server/
 * launch.rs) so the form warns on exactly the addresses the boot note does.
 */
import test from 'node:test';
import assert from 'node:assert/strict';
import { communityExposureWarning, isPrivateBindIp } from './community.ts';

test('recognises addresses the internet cannot reach', () => {
  for (const ip of [
    '10.0.0.1',
    '192.168.1.5',
    '172.16.0.1',
    '127.0.0.1',
    '169.254.1.1',
    '100.74.133.65', // Tailscale
    '::1',
    'fd00::1',
    'fe80::1',
  ]) {
    assert.equal(isPrivateBindIp(ip), true, ip);
  }
});

test('leaves public and empty addresses alone', () => {
  for (const ip of [
    '0.0.0.0',
    '8.8.8.8',
    '100.63.255.255',
    '100.128.0.1',
    '203.0.113.5',
    '2001:4860:4860::8888',
    '',
    '   ',
    'not-an-ip',
    '999.1.1.1',
  ]) {
    assert.equal(isPrivateBindIp(ip), false, ip);
  }
});

test('warns only when listing is on and the bind IP is private', () => {
  assert.equal(communityExposureWarning(false, '10.0.0.1'), null);
  assert.equal(communityExposureWarning(true, ''), null);
  assert.equal(communityExposureWarning(true, '203.0.113.5'), null);
  const warning = communityExposureWarning(true, ' 100.74.133.65 ');
  assert.match(warning ?? '', /100\.74\.133\.65/);
  assert.match(warning ?? '', /joins will time out/);
});
