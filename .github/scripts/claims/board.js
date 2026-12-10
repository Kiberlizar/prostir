// The organisation's project board. GITHUB_TOKEN cannot reach an organisation's project,
// so the board takes its own fine-grained token (PROJECT_TOKEN, Projects read and write
// on the organisation). Without the token every board step is skipped and the rest of
// the bot still works. GraphQL is called with fetch: github-script v8 gives the script
// no way to make a second Octokit client.
//
// The bot writes two fields: Status (a single select) and Estimate (text, the planned
// time of a claim, such as "2w (until 2026-12-24)", empty when nobody holds the issue).
// Both, and Status's options, are looked up by name on each run, so renaming or
// recreating one does not silently write a stale id; a name that is missing stops the
// run with an error.
//
// The board holds issues only. A pull request shows on its issue's card as linked, so
// the bot never adds one, and the daily pass removes those of this repository (the
// board is shared with other repositories, whose items are left alone).
//
// GitHub limits how fast content may be created ("secondary rate limits"): mutations
// are spaced a second apart, and a request that hits a limit waits as GitHub says and
// is tried again, so the first pass over a few hundred issues finishes in one run. An
// event run waits only so long (`retryBudgetMs`) and then fails with a clear line in the
// log, so it ends within its job's time limit; the daily pass sets the board right.

'use strict';

const { STATUS } = require('./rules.js');

const PROJECT_ID = 'PVT_kwDOFXLTvM4BvRgA';
const STATUS_FIELD = 'Status';
const ESTIMATE_FIELD = 'Estimate';

const FIELDS_QUERY = `
query($project: ID!) {
  node(id: $project) {
    ... on ProjectV2 {
      fields(first: 50) {
        nodes {
          ... on ProjectV2FieldCommon { id name dataType }
          ... on ProjectV2SingleSelectField { options { id name } }
        }
      }
    }
  }
}`;

// Each item's two values, under the aliases "status" and "estimate".
const ITEM_VALUES = `
  status: fieldValueByName(name: $statusName) {
    ... on ProjectV2ItemFieldSingleSelectValue { optionId }
  }
  estimate: fieldValueByName(name: $estimateName) {
    ... on ProjectV2ItemFieldTextValue { text }
  }`;

const ISSUE_ITEMS_QUERY = `
query($issue: ID!, $statusName: String!, $estimateName: String!) {
  node(id: $issue) {
    ... on Issue {
      projectItems(first: 50) {
        nodes {
          id
          project { id }
          ${ITEM_VALUES}
        }
      }
    }
  }
}`;

const PROJECT_ITEMS_QUERY = `
query($project: ID!, $after: String, $statusName: String!, $estimateName: String!) {
  node(id: $project) {
    ... on ProjectV2 {
      items(first: 100, after: $after) {
        pageInfo { hasNextPage endCursor }
        nodes {
          id
          content {
            __typename
            ... on Issue { id number state repository { nameWithOwner } }
            ... on PullRequest { number repository { nameWithOwner } }
          }
          ${ITEM_VALUES}
        }
      }
    }
  }
}`;

const ADD_ITEM = `
mutation($project: ID!, $content: ID!) {
  addProjectV2ItemById(input: { projectId: $project, contentId: $content }) { item { id } }
}`;

const DELETE_ITEM = `
mutation($project: ID!, $item: ID!) {
  deleteProjectV2Item(input: { projectId: $project, itemId: $item }) { deletedItemId }
}`;

const SET_STATUS = `
mutation($project: ID!, $item: ID!, $field: ID!, $option: String!) {
  updateProjectV2ItemFieldValue(
    input: { projectId: $project, itemId: $item, fieldId: $field, value: { singleSelectOptionId: $option } }
  ) { projectV2Item { id } }
}`;

const SET_TEXT = `
mutation($project: ID!, $item: ID!, $field: ID!, $text: String!) {
  updateProjectV2ItemFieldValue(
    input: { projectId: $project, itemId: $item, fieldId: $field, value: { text: $text } }
  ) { projectV2Item { id } }
}`;

const CLEAR_VALUE = `
mutation($project: ID!, $item: ID!, $field: ID!) {
  clearProjectV2ItemFieldValue(input: { projectId: $project, itemId: $item, fieldId: $field }) { projectV2Item { id } }
}`;

const MUTATION_SPACING_MS = 1000;
const MAX_ATTEMPTS = 6;
const PROGRESS_EVERY = 50;

function disabledBoard() {
  return {
    enabled: false,
    async setStatus() {},
    async reconcile() {},
  };
}

function wait(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

// How long to wait before trying a request again, or null when it should not be tried
// again. GitHub says "retry-after" for secondary limits and "x-ratelimit-reset" for
// the hourly one; without either, the wait doubles from a minute.
function retryDelay(response, json, attempt, nowMs) {
  const header = (name) => (response.headers && response.headers.get ? response.headers.get(name) ?? null : null);
  const messages = [json.message || '', ...(json.errors || []).map((e) => `${e.type || ''} ${e.message || ''}`)].join(' ');
  const limited =
    response.status === 429 ||
    /RATE_LIMITED|rate limit/i.test(messages) ||
    (response.status === 403 && (header('retry-after') !== null || header('x-ratelimit-remaining') === '0'));
  if (!limited) return null;
  const retryAfter = Number(header('retry-after'));
  if (Number.isFinite(retryAfter) && retryAfter > 0) return retryAfter * 1000;
  const reset = Number(header('x-ratelimit-reset'));
  if (header('x-ratelimit-remaining') === '0' && Number.isFinite(reset) && reset > 0) {
    return Math.max(reset * 1000 - nowMs, 0) + 1000;
  }
  return 60000 * 2 ** attempt;
}

function sameRepo(content, repoFullName) {
  return Boolean(content.repository) && content.repository.nameWithOwner.toLowerCase() === String(repoFullName).toLowerCase();
}

function makeBoard({
  token,
  log,
  dryRun,
  fetchImpl = globalThis.fetch,
  url,
  sleep = wait,
  clock = Date.now,
  retryBudgetMs = Infinity,
}) {
  if (!token) {
    log.notice('PROJECT_TOKEN is not set, so the project board is left as it is. Everything else still runs.');
    return disabledBoard();
  }
  const endpoint = url || process.env.GITHUB_GRAPHQL_URL || 'https://api.github.com/graphql';
  let lastMutationAt = null;
  let waited = 0;

  async function graphql(query, variables) {
    const mutation = query.trimStart().startsWith('mutation');
    for (let attempt = 0; ; attempt += 1) {
      if (mutation && lastMutationAt !== null) {
        const gap = lastMutationAt + MUTATION_SPACING_MS - clock();
        if (gap > 0) await sleep(gap);
      }
      const response = await fetchImpl(endpoint, {
        method: 'POST',
        headers: {
          Authorization: `bearer ${token}`,
          'Content-Type': 'application/json',
          'User-Agent': 'prostir-claims',
        },
        body: JSON.stringify({ query, variables }),
      });
      if (mutation) lastMutationAt = clock();
      const json = await response.json().catch(() => ({}));
      if (response.ok && !json.errors) return json.data;
      const delay = attempt + 1 < MAX_ATTEMPTS ? retryDelay(response, json, attempt, clock()) : null;
      if (delay === null) {
        const detail = json.errors ? json.errors.map((e) => e.message).join('; ') : `HTTP ${response.status}`;
        throw new Error(`Project board request failed: ${detail}`);
      }
      if (waited + delay > retryBudgetMs) {
        throw new Error(
          `Project board rate limit: GitHub asks to wait ${Math.round(delay / 1000)} s more, longer than this run ` +
            'may take. The board is left as it is; the daily pass sets it right.',
        );
      }
      log.info(`Project board rate limit: waiting ${Math.round(delay / 1000)} s before trying again.`);
      waited += delay;
      await sleep(delay);
    }
  }

  let fields = null;
  async function boardFields() {
    if (!fields) {
      const data = await graphql(FIELDS_QUERY, { project: PROJECT_ID });
      const nodes = (data && data.node && data.node.fields && data.node.fields.nodes) || [];
      const status = nodes.find((f) => f.name === STATUS_FIELD && f.dataType === 'SINGLE_SELECT');
      const estimate = nodes.find((f) => f.name === ESTIMATE_FIELD && f.dataType === 'TEXT');
      if (!status) throw new Error(`The board has no single-select field named "${STATUS_FIELD}".`);
      if (!estimate) throw new Error(`The board has no text field named "${ESTIMATE_FIELD}".`);
      const options = new Map();
      for (const name of Object.values(STATUS)) {
        const option = status.options.find((o) => o.name === name);
        if (!option) {
          throw new Error(`The board's Status field has no option named "${name}". Rename it back or update the bot.`);
        }
        options.set(name, option.id);
      }
      fields = { statusId: status.id, estimateId: estimate.id, options };
    }
    return fields;
  }

  const names = { statusName: STATUS_FIELD, estimateName: ESTIMATE_FIELD };

  async function addItem(issue) {
    const data = await graphql(ADD_ITEM, { project: PROJECT_ID, content: issue.node_id });
    return data.addProjectV2ItemById.item.id;
  }

  // Writes only what differs. `estimate`: a text to show, null to clear, undefined to
  // leave as it is. Returns whether anything was (or in a dry run would be) written.
  async function apply(issue, status, current, estimate) {
    const { statusId, estimateId, options } = await boardFields();
    const option = options.get(status);
    const statusChanges = !current || current.optionId !== option;
    const currentEstimate = current ? current.estimate : null;
    const estimateChanges = estimate !== undefined && (estimate || null) !== (currentEstimate || null);
    if (!statusChanges && !estimateChanges) return false;
    if (dryRun) {
      const parts = [];
      if (statusChanges) parts.push(`set #${issue.number} to ${status}${current ? '' : ' (adding it to the board)'}`);
      if (estimateChanges) parts.push(estimate ? `set its Estimate to "${estimate}"` : 'clear its Estimate');
      log.info(`Dry run: would ${parts.join(' and ')}.`);
      return true;
    }
    const itemId = current ? current.itemId : await addItem(issue);
    if (statusChanges) {
      await graphql(SET_STATUS, { project: PROJECT_ID, item: itemId, field: statusId, option });
      log.info(`Set #${issue.number} to ${status}.`);
    }
    if (estimateChanges) {
      if (estimate) await graphql(SET_TEXT, { project: PROJECT_ID, item: itemId, field: estimateId, text: estimate });
      else await graphql(CLEAR_VALUE, { project: PROJECT_ID, item: itemId, field: estimateId });
      log.info(estimate ? `Set the Estimate of #${issue.number} to "${estimate}".` : `Cleared the Estimate of #${issue.number}.`);
    }
    return true;
  }

  function current(node) {
    return {
      itemId: node.id,
      optionId: node.status ? node.status.optionId : null,
      estimate: node.estimate ? node.estimate.text : null,
    };
  }

  return {
    enabled: true,

    // One issue, after an event. `issue` is the REST issue (number and node_id).
    async setStatus(issue, status, estimate) {
      await boardFields();
      const data = await graphql(ISSUE_ITEMS_QUERY, { issue: issue.node_id, ...names });
      const items = (data.node && data.node.projectItems && data.node.projectItems.nodes) || [];
      const item = items.find((node) => node.project && node.project.id === PROJECT_ID);
      await apply(issue, status, item ? current(item) : null, estimate);
    },

    // The daily pass. `wanted` is every open issue of the repository with the status
    // the rule gives and its estimate ({ issue, status, estimate }). Closed issues of
    // the repository that are on the board go to Done (closed by hand or as not planned
    // too) with no estimate, and the repository's pull requests are taken off the board.
    async reconcile(wanted, repoFullName) {
      await boardFields();
      const byContent = new Map();
      const closed = [];
      const pulls = [];
      let after = null;
      for (;;) {
        const data = await graphql(PROJECT_ITEMS_QUERY, { project: PROJECT_ID, after, ...names });
        const items = data.node.items;
        for (const node of items.nodes) {
          const content = node.content || {};
          if (content.__typename === 'PullRequest' && sameRepo(content, repoFullName)) {
            pulls.push({ itemId: node.id, number: content.number });
          } else if (content.__typename === 'Issue') {
            byContent.set(content.id, current(node));
            if (sameRepo(content, repoFullName) && content.state === 'CLOSED') {
              closed.push({ issue: { number: content.number, node_id: content.id }, status: STATUS.DONE, estimate: null });
            }
          }
        }
        if (!items.pageInfo.hasNextPage) break;
        after = items.pageInfo.endCursor;
      }
      const verb = dryRun ? 'would change' : 'changed';
      for (const pull of pulls) {
        if (dryRun) {
          log.info(`Dry run: would remove pull request #${pull.number} from the board.`);
        } else {
          await graphql(DELETE_ITEM, { project: PROJECT_ID, item: pull.itemId });
          log.info(`Removed pull request #${pull.number} from the board.`);
        }
      }
      const all = [...wanted, ...closed];
      let changed = 0;
      for (const [index, { issue, status, estimate }] of all.entries()) {
        if (await apply(issue, status, byContent.get(issue.node_id) || null, estimate)) changed += 1;
        if ((index + 1) % PROGRESS_EVERY === 0) log.info(`Board: ${index + 1} of ${all.length} checked, ${changed} ${verb}.`);
      }
      log.info(
        `Board: ${wanted.length} open and ${closed.length} closed issues checked, ${changed} ${verb}; ` +
          `${pulls.length} pull requests ${dryRun ? 'would be removed' : 'removed'}.`,
      );
    },
  };
}

module.exports = { makeBoard, PROJECT_ID };
