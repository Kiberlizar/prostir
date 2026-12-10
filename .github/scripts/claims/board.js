// The organisation's project board. GITHUB_TOKEN cannot reach an organisation's project,
// so the board takes its own fine-grained token (PROJECT_TOKEN, Projects read and write
// on the organisation). Without the token every board step is skipped and the rest of
// the bot still works. GraphQL is called with fetch: github-script v8 gives the script
// no way to make a second Octokit client.
//
// The option ids of the Status field are looked up by name on each run, so renaming or
// recreating an option does not silently write a stale id; a name that is missing
// stops the run with an error.
//
// The board holds issues only. A pull request shows on its issue's card as linked, so
// the bot never adds one, and the daily pass removes any it finds.
//
// GitHub limits how fast content may be created ("secondary rate limits"): mutations
// are spaced a second apart, and a request that hits a limit waits as GitHub says and
// is tried again, so the first pass over a few hundred issues finishes in one run.

'use strict';

const { STATUS } = require('./rules.js');

const PROJECT_ID = 'PVT_kwDOFXLTvM4BvRgA';
const STATUS_FIELD_ID = 'PVTSSF_lADOFXLTvM4BvRgAzhtSVfo';

const FIELD_QUERY = `
query($field: ID!) {
  node(id: $field) {
    ... on ProjectV2SingleSelectField { name options { id name } }
  }
}`;

const ISSUE_ITEMS_QUERY = `
query($issue: ID!, $fieldName: String!) {
  node(id: $issue) {
    ... on Issue {
      projectItems(first: 50) {
        nodes {
          id
          project { id }
          fieldValueByName(name: $fieldName) {
            ... on ProjectV2ItemFieldSingleSelectValue { optionId }
          }
        }
      }
    }
  }
}`;

const PROJECT_ITEMS_QUERY = `
query($project: ID!, $after: String, $fieldName: String!) {
  node(id: $project) {
    ... on ProjectV2 {
      items(first: 100, after: $after) {
        pageInfo { hasNextPage endCursor }
        nodes {
          id
          content {
            __typename
            ... on Issue { id number state repository { nameWithOwner } }
            ... on PullRequest { number }
          }
          fieldValueByName(name: $fieldName) {
            ... on ProjectV2ItemFieldSingleSelectValue { optionId }
          }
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

const MUTATION_SPACING_MS = 1000;
const MAX_ATTEMPTS = 6;
const PROGRESS_EVERY = 50;

const SET_STATUS = `
mutation($project: ID!, $item: ID!, $field: ID!, $option: String!) {
  updateProjectV2ItemFieldValue(
    input: { projectId: $project, itemId: $item, fieldId: $field, value: { singleSelectOptionId: $option } }
  ) { projectV2Item { id } }
}`;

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

function makeBoard({ token, log, dryRun, fetchImpl = globalThis.fetch, url, sleep = wait, clock = Date.now }) {
  if (!token) {
    log.notice('PROJECT_TOKEN is not set, so the project board is left as it is. Everything else still runs.');
    return disabledBoard();
  }
  const endpoint = url || process.env.GITHUB_GRAPHQL_URL || 'https://api.github.com/graphql';

  let lastMutationAt = null;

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
      log.info(`Project board rate limit: waiting ${Math.round(delay / 1000)} s before trying again.`);
      await sleep(delay);
    }
  }

  let field = null;
  async function statusField() {
    if (!field) {
      const data = await graphql(FIELD_QUERY, { field: STATUS_FIELD_ID });
      const node = data && data.node;
      if (!node || !node.options) {
        throw new Error(`The Status field ${STATUS_FIELD_ID} was not found on the project board.`);
      }
      const options = new Map();
      for (const name of Object.values(STATUS)) {
        const option = node.options.find((o) => o.name === name);
        if (!option) {
          throw new Error(`The board's Status field has no option named "${name}". Rename it back or update the bot.`);
        }
        options.set(name, option.id);
      }
      field = { name: node.name, options };
    }
    return field;
  }

  async function addItem(issue) {
    const data = await graphql(ADD_ITEM, { project: PROJECT_ID, content: issue.node_id });
    return data.addProjectV2ItemById.item.id;
  }

  // Writes only when the item is missing or its Status differs.
  async function apply(issue, status, current) {
    const { options } = await statusField();
    const option = options.get(status);
    if (current && current.optionId === option) return false;
    if (dryRun) {
      log.info(`Dry run: would set #${issue.number} to ${status}${current ? '' : ' (adding it to the board)'}.`);
      return true;
    }
    const itemId = current ? current.itemId : await addItem(issue);
    await graphql(SET_STATUS, { project: PROJECT_ID, item: itemId, field: STATUS_FIELD_ID, option });
    log.info(`Set #${issue.number} to ${status}.`);
    return true;
  }

  function current(node) {
    return { itemId: node.id, optionId: node.fieldValueByName ? node.fieldValueByName.optionId : null };
  }

  return {
    enabled: true,

    // One issue, after an event. `issue` is the REST issue (number and node_id).
    async setStatus(issue, status) {
      const { name } = await statusField();
      const data = await graphql(ISSUE_ITEMS_QUERY, { issue: issue.node_id, fieldName: name });
      const items = (data.node && data.node.projectItems && data.node.projectItems.nodes) || [];
      const item = items.find((node) => node.project && node.project.id === PROJECT_ID);
      await apply(issue, status, item ? current(item) : null);
    },

    // The daily pass. `wanted` is every open issue of the repository with the status
    // the rule gives ({ issue, status }). Closed issues of the repository that are on
    // the board go to Done (closed by hand or as not planned too), and pull requests
    // are taken off the board.
    async reconcile(wanted, repoFullName) {
      const { name } = await statusField();
      const byContent = new Map();
      const closed = [];
      const pulls = [];
      let after = null;
      for (;;) {
        const data = await graphql(PROJECT_ITEMS_QUERY, { project: PROJECT_ID, after, fieldName: name });
        const items = data.node.items;
        for (const node of items.nodes) {
          const content = node.content || {};
          if (content.__typename === 'PullRequest') {
            pulls.push({ itemId: node.id, number: content.number });
          } else if (content.__typename === 'Issue') {
            byContent.set(content.id, current(node));
            const ours = content.repository && content.repository.nameWithOwner.toLowerCase() === String(repoFullName).toLowerCase();
            if (ours && content.state === 'CLOSED') {
              closed.push({ issue: { number: content.number, node_id: content.id }, status: STATUS.DONE });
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
      for (const [index, { issue, status }] of all.entries()) {
        if (await apply(issue, status, byContent.get(issue.node_id) || null)) changed += 1;
        if ((index + 1) % PROGRESS_EVERY === 0) log.info(`Board: ${index + 1} of ${all.length} checked, ${changed} ${verb}.`);
      }
      log.info(
        `Board: ${wanted.length} open and ${closed.length} closed issues checked, ${changed} ${verb}; ` +
          `${pulls.length} pull requests ${dryRun ? 'would be removed' : 'removed'}.`,
      );
    },
  };
}

module.exports = { makeBoard, PROJECT_ID, STATUS_FIELD_ID };
