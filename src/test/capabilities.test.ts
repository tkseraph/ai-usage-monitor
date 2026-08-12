import { describe, expect, it } from 'vitest';
import { capabilityAvailable, connectionCompatible } from '../components/AddMonitorModal';
import type { AuthorizationConnection, Capability } from '../types';

const capabilities: Capability[] = [
  {
    id: 'alibaba.coding_plan.usage',
    provider: 'alibaba',
    monitorType: 'coding',
    products: ['Alibaba Coding Plan'],
    status: 'experimental',
    acceptedScopes: ['alibaba.coding_plan.console_session'],
    sourceLabel: 'Experimental Console RPC',
  },
  {
    id: 'alibaba.bss.account_balance',
    provider: 'alibaba',
    monitorType: 'api',
    products: ['Alibaba Cloud account balance'],
    status: 'verified',
    acceptedScopes: ['alibaba.bss.access_key'],
    sourceLabel: 'BSS QueryAccountBalance',
  },
];

function connection(overrides: Partial<AuthorizationConnection>): AuthorizationConnection {
  return {
    id: 'connection-1',
    provider: 'alibaba',
    method: 'manual',
    credentialKind: 'access_key_pair',
    label: 'Billing key',
    status: 'active',
    scopeId: 'alibaba.bss.access_key',
    linkedMonitorCount: 1,
    createdAt: '2026-08-09T00:00:00Z',
    updatedAt: '2026-08-09T00:00:00Z',
    ...overrides,
  };
}

describe('capabilityAvailable', () => {
  it('allows verified and explicitly experimental native capabilities', () => {
    expect(capabilityAvailable(capabilities, 'alibaba', 'api', true)).toBe(true);
    expect(capabilityAvailable(capabilities, 'alibaba', 'coding', true)).toBe(true);
  });

  it('keeps browser demo navigation available without claiming native support', () => {
    expect(capabilityAvailable(capabilities, 'alibaba', 'coding', false)).toBe(true);
  });
});

describe('connectionCompatible', () => {
  const billingCapability = capabilities[1];

  it('accepts the exact capability scope', () => {
    expect(connectionCompatible(connection({}), 'alibaba', billingCapability, false, true)).toBe(true);
  });

  it('rejects missing or wider provider-only scope in the native build', () => {
    expect(connectionCompatible(connection({ scopeId: undefined }), 'alibaba', billingCapability, false, true)).toBe(false);
    expect(connectionCompatible(connection({ scopeId: 'alibaba.qwen.oauth' }), 'alibaba', billingCapability, false, true)).toBe(false);
  });

  it('rejects inactive and cross-provider connections', () => {
    expect(connectionCompatible(connection({ status: 'auth_required' }), 'alibaba', billingCapability, false, true)).toBe(false);
    expect(connectionCompatible(connection({ provider: 'openai' }), 'alibaba', billingCapability, false, true)).toBe(false);
  });

  it('rejects delegated CLI connections when no reviewed OAuth flow exists', () => {
    expect(connectionCompatible(connection({ method: 'oauth_cli' }), 'alibaba', billingCapability, false, true)).toBe(false);
  });
});
