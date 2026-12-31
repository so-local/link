# Hermes's own gate before a message, before and after Link's fix, on a
# session with a turn lost in a restart. BEFORE, AFTER and CLOSE are the
# test's.
import asyncio
import textwrap

GATE = """
    async def prompt(self, session_id):
{gate}
            raise RuntimeError('refused')
        return 'sent'
"""


def server(gate, close=''):
    body = GATE.format(gate=gate.strip('\n').rsplit('\n', 1)[0])
    scope = {}
    exec('class Server(Base):\n' + close + textwrap.indent(textwrap.dedent(body), '    '), {'Base': Base}, scope)
    return scope['Server']()


class Base:
    def __init__(self):
        self.asked = []
        self._snapshots = {'s1': {'pending': [
            {'admission_id': 'lost', 'status': 'unknown', 'execution_generation': 3},
            {'admission_id': 'next', 'status': 'queued', 'execution_generation': 3},
        ]}}

    def _has_unknown(self, session_id):
        return any(row['status'] == 'unknown' for row in self._snapshots[session_id]['pending'])

    async def _client(self):
        return self

    async def rpc(self, method, **params):
        self.asked.append((method, params))

    async def _refresh_unknown(self, session_id):
        closed = [params['admission_id'] for _, params in self.asked]
        pending = self._snapshots[session_id]['pending']
        self._snapshots[session_id]['pending'] = [row for row in pending if row['admission_id'] not in closed]


try:
    asyncio.run(server(BEFORE).prompt('s1'))
except RuntimeError:
    pass
else:
    raise AssertionError('Hermes goes on past a lost turn by itself: drop the fix')

fixed = server(AFTER, CLOSE.rsplit('    async def _refresh_unknown_for_prompt', 1)[0])
assert asyncio.run(fixed.prompt('s1')) == 'sent'
# Only the lost turn is closed, once, and as the one that was read.
assert fixed.asked == [('prompt.resolve_unknown',
                        {'session_id': 's1', 'admission_id': 'lost', 'execution_generation': 3})]
