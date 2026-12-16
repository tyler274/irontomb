"""Executed by the pinned Plane pytest environment, never by the default suite."""
import json
import os
import sys
from pathlib import Path

import pytest
from plane.tests.conftest import api_client, create_user, mock_celery, mock_redis, session_client, user_data, workspace
from plane.db.models import Issue, Project, ProjectMember, State, User, WorkspaceMember
from rest_framework.test import APIClient


def local_only(event, args):
    if event == 'socket.connect' and not isinstance(args[1], str):
        raise RuntimeError('network disabled during replay')


sys.addaudithook(local_only)


@pytest.mark.django_db(transaction=True)
def test_trace(session_client, workspace, create_user, mock_celery, mock_redis):
    project = Project.objects.create(name='Fixture', identifier='FX', workspace=workspace)
    guest = User.objects.create(email='guest@example.invalid', username='guest')
    WorkspaceMember.objects.create(workspace=workspace, member=guest, role=5)
    for user, role in [(guest, 5), (create_user, 20)]:
        ProjectMember.objects.create(project=project, member=user, workspace=workspace, role=role)
    State.objects.create(project=project, workspace=workspace, name='Todo', group='unstarted', default=True)
    viewer = APIClient()
    viewer.force_authenticate(user=guest)
    url = f'/api/workspaces/{workspace.slug}/projects/{project.pk}/issues/'
    output = Path(os.environ['TRACE_DIR'])
    events = []
    ids = {}
    for action, key, value in json.loads((output / 'ops').read_text()):
        if action == 'create':
            response = session_client.post(url, {'name': value}, format='json')
            if response.status_code == 201:
                ids[key] = str(response.data['id'])
        else:
            client, field = (viewer, 'name') if action == 'guest_edit' else (session_client, 'sort_order')
            response = client.patch(f'{url}{ids[key]}/', {field: value}, format='json')
        names = {v: k for k, v in ids.items()}
        listing = session_client.get(url, {'order_by': 'sort_order'})
        assert listing.status_code == 200
        rows = listing.data['results'] if isinstance(listing.data, dict) else listing.data
        order = [names[str(row['id'])] for row in rows]
        state = {names[str(item.pk)]: [item.name, item.state.name, item.sort_order]
                 for item in Issue.objects.filter(project=project).select_related('state')}
        events.append([response.status_code, order, state])
    (output / 'observations').write_text(json.dumps(events))
