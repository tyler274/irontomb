"""Validate the Plane MCP operation inventory offline. Never execute ledger commands."""
import json
import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PIN = '44112ce6e2110fb9fa0e81f1ed9125877db77737'
BASELINE = {
    'tools': 33,
    'operations': 233,
    'aliases': 169,
    'unmapped': 7,
    'retained': 1,
    'retired': 177,
}
CATEGORIES = ('local', 'service-only', 'unsupported', 'intentionally_different')
OWNERS = {'I38', 'I39', 'I40'}
STUB = re.compile(r'\b(stub|todo|tbd|placeholder|passing|verified|implemented)\b', re.I)
COUNT_KEYS = ('tools', 'operations', 'aliases', 'unmapped', 'retained', 'retired')
FIXTURES = {
    'multi_operation_tool': 'tests/mcp/inventory/fixtures/multi_operation_tool.json',
    'alias': 'tests/mcp/inventory/fixtures/alias.json',
    'service_only_action': 'tests/mcp/inventory/fixtures/service_only_action.json',
    'linear_agent_sequence': 'tests/mcp/inventory/fixtures/linear_agent_sequence.json',
}
SEQUENCE = ('query_issue', 'check_state', 'update_status', 'append_comment')


def text(value):
    return isinstance(value, str) and bool(value.strip()) and value == value.strip()


def relative(value):
    return text(value) and '\\' not in value and not {'', '.', '..'}.intersection(value.split('/'))


def strings(value):
    return isinstance(value, list) and all(text(item) for item in value) and len(value) == len(set(value))


def load_json(path):
    try:
        data = json.loads(path.read_text())
    except (OSError, ValueError) as error:
        raise ValueError(f'{path.name}: unreadable fixture') from error
    if not isinstance(data, dict):
        raise ValueError(f'{path.name}: fixture must be an object')
    return data


def counts(data):
    return {
        'tools': len(data['tool']),
        'operations': len(data['operation']),
        'aliases': len(data['alias']),
        'unmapped': len(data['unmapped']),
        'retained': len(data['retained']),
        'retired': len(data['alias']) + len(data['unmapped']) + len(data['retained']),
    }


def validate(data, expected, root=ROOT):
    reference = data.get('reference')
    if not isinstance(reference, dict) or reference.get('plane_mcp') != PIN:
        raise ValueError('reference pin must be the recounted Plane MCP revision')
    if reference.get('source') != 'plane_mcp/tools/registry.py' or reference.get('recounted') is not True:
        raise ValueError('inventory must record a recount of the pinned registry')
    if not text(reference.get('method')):
        raise ValueError('recount method is required')

    for section in ('baseline', 'observed', 'drift'):
        row = data.get(section)
        if not isinstance(row, dict):
            raise ValueError(f'missing {section}')
    if {key: data['baseline'].get(key) for key in COUNT_KEYS} != BASELINE:
        raise ValueError('baseline counts must stay at the published 33/233 inventory')

    for key in ('tool', 'operation', 'alias', 'unmapped', 'retained'):
        rows = data.get(key)
        if not isinstance(rows, list) or not rows or not all(isinstance(row, dict) for row in rows):
            raise ValueError(f'missing {key} rows')

    tools = {}
    for row in data['tool']:
        name, source, operations = row.get('name'), row.get('source'), row.get('operations')
        if not text(name) or name in tools or not relative(source) or not source.startswith('plane_mcp/tools/'):
            raise ValueError(f'duplicate or invalid tool {name}')
        if not isinstance(operations, int) or operations < 1:
            raise ValueError(f'{name}: missing operation count')
        tools[name] = row
    if [row['name'] for row in data['tool']] != [row['name'] for row in expected['tools']]:
        raise ValueError('tool order or membership drifted from the recounted catalog')

    operations = {}
    per_tool = {name: 0 for name in tools}
    for row in data['operation']:
        tool, action = row.get('tool'), row.get('action')
        identity = (tool, action)
        if tool not in tools or not text(action) or identity in operations:
            raise ValueError(f'duplicate or missing operation {tool}.{action}')
        if not strings(row.get('requires')) or not strings(row.get('optional')):
            raise ValueError(f'{tool}.{action}: schema requires and optional must be unique names')
        if set(row['requires']) & set(row['optional']):
            raise ValueError(f'{tool}.{action}: schema field listed twice')
        for flag in ('read', 'destructive', 'open_world'):
            if not isinstance(row.get(flag), bool):
                raise ValueError(f'{tool}.{action}: permission {flag} must be boolean')
        if row.get('read') and row.get('destructive'):
            raise ValueError(f'{tool}.{action}: read and destructive cannot both be set')
        compatibility = row.get('compatibility')
        if compatibility not in CATEGORIES:
            raise ValueError(f'{tool}.{action}: compatibility must be a mapped category')
        if row.get('owner') not in OWNERS or not text(row.get('evidence')) or not text(row.get('justification')):
            raise ValueError(f'{tool}.{action}: evidence, owner, and justification are required')
        if tools[tool]['source'] != next(item['source'] for item in expected['tools'] if item['name'] == tool):
            raise ValueError(f'{tool}: source drifted from the recounted catalog')
        if row['evidence'] != f"{tools[tool]['source']}#{action}":
            raise ValueError(f'{tool}.{action}: evidence must cite the pinned tool action')
        if STUB.search(row['justification']) or STUB.search(str(compatibility)):
            raise ValueError(f'{tool}.{action}: stub or passing claim is not inventory')
        if row.get('status') in ('passing', 'verified', 'implemented'):
            raise ValueError(f'{tool}.{action}: stub-as-passing row')
        operations[identity] = row
        per_tool[tool] += 1
    for name, row in tools.items():
        if per_tool[name] != row['operations']:
            raise ValueError(f'{name}: operation count does not match its rows')

    catalog = {(row['tool'], row['action']): row for row in expected['operations']}
    if set(operations) != set(catalog):
        missing = sorted(set(catalog) - set(operations))
        extra = sorted(set(operations) - set(catalog))
        raise ValueError(f'operation catalog mismatch missing={missing[:3]} extra={extra[:3]}')
    for identity, row in operations.items():
        pinned = catalog[identity]
        for field in ('requires', 'optional', 'read', 'destructive', 'open_world'):
            if row[field] != pinned[field]:
                raise ValueError(f'{identity[0]}.{identity[1]}: {field} drifted from the recount')

    aliases = {}
    for row in data['alias']:
        name, tool, action = row.get('name'), row.get('tool'), row.get('action')
        if not text(name) or name in aliases or (tool, action) not in operations:
            raise ValueError(f'duplicate or dangling alias {name}')
        aliases[name] = (tool, action)
    expected_aliases = {row['name']: (row['tool'], row['action']) for row in expected['aliases']}
    if aliases != expected_aliases:
        raise ValueError('alias table drifted from the recounted catalog')

    unmapped = {}
    for row in data['unmapped']:
        name, reason = row.get('name'), row.get('reason')
        if not text(name) or name in unmapped or name in aliases or not text(reason) or STUB.search(reason):
            raise ValueError(f'duplicate, aliased, or unexplained unmapped name {name}')
        unmapped[name] = reason
    if unmapped != {row['name']: row['reason'] for row in expected['unmapped']}:
        raise ValueError('unmapped names drifted from the recounted catalog')

    retained = data['retained']
    if len(retained) != 1 or retained[0] != expected['retained'][0]:
        raise ValueError('retained tool drifted from the recounted catalog')
    if retained[0]['name'] in aliases or retained[0]['name'] in unmapped:
        raise ValueError('retained tool cannot also be an alias or unmapped name')
    if (retained[0]['tool'], retained[0]['action']) not in operations:
        raise ValueError('retained tool does not resolve to an operation')

    observed = counts(data)
    if {key: data['observed'].get(key) for key in COUNT_KEYS} != observed:
        raise ValueError('observed counts do not match the ledger rows')
    permissions = {
        'read': sum(row['read'] for row in data['operation']),
        'destructive': sum(row['destructive'] for row in data['operation']),
        'open_world': sum(row['open_world'] for row in data['operation']),
    }
    if {key: data['observed'].get(key) for key in permissions} != permissions:
        raise ValueError('observed permission counts do not match the ledger rows')
    drift = {key: observed[key] - BASELINE[key] for key in COUNT_KEYS}
    if {key: data['drift'].get(key) for key in COUNT_KEYS} != drift:
        raise ValueError('drift counts do not reconcile baseline and observed rows')
    explanation = data['drift'].get('explanation')
    if not text(explanation):
        raise ValueError('drift explanation is required')
    if any(drift.values()):
        if 'no drift' in explanation.lower() or not all(str(abs(value)) in explanation for value in drift.values() if value):
            raise ValueError('drift explanation must name each nonzero count change')
    elif 'no drift' not in explanation.lower():
        raise ValueError('zero drift still needs an explicit no-drift explanation')

    fixtures = data.get('fixtures')
    if not isinstance(fixtures, dict):
        raise ValueError('missing fixtures')
    for key, path in FIXTURES.items():
        if fixtures.get(key) != path or not relative(path):
            raise ValueError(f'missing fixture {key}')
        fixture = load_json(root / path)
        check_fixture(key, fixture, operations, aliases)
    if fixtures.get('expected') != 'tests/mcp/inventory/expected.json':
        raise ValueError('missing recounted catalog fixture')


def check_fixture(kind, fixture, operations, aliases):
    if kind == 'multi_operation_tool':
        tool, actions = fixture.get('tool'), fixture.get('actions')
        if tool != 'workitem_comment' or not isinstance(actions, list) or len(actions) < 2:
            raise ValueError('multi-operation fixture must name one tool with several actions')
        if actions != [action for name, action in operations if name == tool]:
            raise ValueError('multi-operation fixture drifted from the ledger')
        return
    if kind == 'alias':
        name = fixture.get('name')
        if aliases.get(name) != (fixture.get('tool'), fixture.get('action')):
            raise ValueError('alias fixture drifted from the ledger')
        return
    if kind == 'service_only_action':
        row = operations.get((fixture.get('tool'), fixture.get('action')))
        if not row or row['compatibility'] != 'service-only' or fixture.get('compatibility') != 'service-only':
            raise ValueError('service-only fixture must point at a service-only operation')
        for field in ('requires', 'optional', 'read', 'destructive', 'open_world'):
            if fixture.get(field) != row[field]:
                raise ValueError('service-only fixture drifted from the ledger')
        if not row['open_world']:
            raise ValueError('service-only fixture must keep the open-world permission')
        return
    steps = fixture.get('steps')
    if fixture.get('name') != 'linear_agent_workflow' or not isinstance(steps, list):
        raise ValueError('Linear agent fixture must be a sanitized sequence')
    if [step.get('op') for step in steps] != list(SEQUENCE):
        raise ValueError('Linear agent fixture must query, check, update, then comment')
    blob = json.dumps(fixture)
    if re.search(r'https?://|@|linear\.app|ghp_|github_pat_', blob, re.I):
        raise ValueError('Linear agent fixture must stay synthetic')
    for step in steps:
        if step.get('issue') != 'SYN-1' or set(step) - {'op', 'issue', 'state', 'body'}:
            raise ValueError('Linear agent fixture must use synthetic identifiers only')


def load(root=ROOT):
    ledger = tomllib.loads((root / 'roadmap/mcp.toml').read_text())
    expected = load_json(root / 'tests/mcp/inventory/expected.json')
    if expected.get('plane_mcp') != PIN:
        raise ValueError('expected catalog is not pinned to the recounted revision')
    validate(ledger, expected, root)
    return ledger


if __name__ == '__main__':
    try:
        ledger = load()
    except (OSError, ValueError, KeyError, TypeError) as error:
        raise SystemExit(f'Invalid MCP inventory: {error}') from None
    observed = counts(ledger)
    print(
        f"Validated {observed['tools']} tools, {observed['operations']} operations, "
        f"{observed['aliases']} aliases; no MCP operations executed."
    )
