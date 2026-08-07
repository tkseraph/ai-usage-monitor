import type { ProviderDefinition, ProviderId } from '../types';

export const PROVIDERS: ProviderDefinition[] = [
  {
    id: 'openai', name: 'OpenAI', nameZh: 'OpenAI', short: 'OA', accent: '#6366f1', tint: '#262755',
    codingProducts: ['Codex'], apiProducts: ['OpenAI API'],
  },
  {
    id: 'alibaba', name: 'Alibaba Cloud', nameZh: '阿里云', short: 'QW', accent: '#a78bfa', tint: '#3a2f5c',
    codingProducts: ['Qwen Code'], apiProducts: ['Model Studio / DashScope'],
  },
  {
    id: 'moonshot', name: 'Moonshot AI', nameZh: 'Moonshot AI', short: 'KM', accent: '#8b5cf6', tint: '#332558',
    codingProducts: ['Kimi Coding'], apiProducts: ['Moonshot API'],
  },
  {
    id: 'zhipu', name: 'Zhipu AI', nameZh: '智谱 AI', short: 'GL', accent: '#818cf8', tint: '#2d315e',
    codingProducts: ['GLM Coding Plan'], apiProducts: ['BigModel API'],
  },
  {
    id: 'deepseek', name: 'DeepSeek', nameZh: 'DeepSeek', short: 'DS', accent: '#7c83e6', tint: '#2b3056',
    codingProducts: [], apiProducts: ['DeepSeek API'],
  },
  {
    id: 'google', name: 'Google', nameZh: 'Google', short: 'GE', accent: '#c69b55', tint: '#4a3923',
    codingProducts: ['Gemini CLI', 'Gemini Code Assist'], apiProducts: ['Gemini API'],
  },
  {
    id: 'anthropic', name: 'Anthropic', nameZh: 'Anthropic', short: 'AN', accent: '#b98c74', tint: '#4b3028',
    codingProducts: ['Claude Code'], apiProducts: ['Anthropic API'],
  },
];

export const VERIFIED_CAPABILITIES: Record<ProviderId, { coding: boolean; api: boolean }> = {
  openai: { coding: true, api: true },
  alibaba: { coding: false, api: false },
  zhipu: { coding: true, api: false },
  moonshot: { coding: true, api: true },
  deepseek: { coding: false, api: true },
  google: { coding: true, api: false },
  anthropic: { coding: true, api: true },
};

export const PROVIDER_MAP = Object.fromEntries(PROVIDERS.map((provider) => [provider.id, provider])) as Record<ProviderId, ProviderDefinition>;
