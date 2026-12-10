'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { makeApi } = require('./api.js');

// A fake Octokit client that records which repository each call names.
function fakeGithub() {
  const calls = [];
  const record = (name) => async (params) => {
    calls.push([name, params]);
    return { data: name === 'permission' ? { role_name: 'read', permission: 'read' } : { number: params.issue_number } };
  };
  const github = {
    rest: {
      issues: { get: record('get'), listForRepo: 'listForRepo', listComments: 'listComments' },
      pulls: { list: 'pulls' },
      repos: { getCollaboratorPermissionLevel: record('permission') },
    },
    async paginate(route, params) {
      calls.push([typeof route === 'string' ? route : 'route', params]);
      return [];
    },
    async request(route, params) {
      calls.push([route, params]);
      return { data: { items: [] } };
    },
  };
  return { github, calls };
}

const silent = { info() {}, notice() {}, warning() {} };

test('every call names the repository of the run, not prostir', async () => {
  const { github, calls } = fakeGithub();
  const api = makeApi({ github, owner: 'prostir-app', repo: 'site', log: silent, dryRun: true });
  assert.equal(api.repoFullName, 'prostir-app/site');
  await api.getIssue(3);
  await api.listOpenIssues();
  await api.listOpenPulls();
  await api.isMaintainer('ann');
  await api.openAssignedIssues('ann');
  await api.searchOpenMentioning(3);
  for (const [name, params] of calls) {
    if (name === 'GET /search/issues') {
      assert.match(params.q, /^repo:prostir-app\/site /);
    } else {
      assert.equal(params.owner, 'prostir-app', name);
      assert.equal(params.repo, 'site', name);
    }
  }
  assert.equal(calls.length, 6);
});
