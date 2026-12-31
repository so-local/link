# Hermes's own check of a configured Anthropic address, before and after
# Link's fix, on the addresses Link hands it. ADDRESSES, BEFORE, AFTER and
# METADATA are the test's.
import sys
import types
from urllib.parse import urlparse


def base_url_hostname(url):
    return (urlparse(url).hostname or '').lower()


def _detect_api_mode_for_url(url):
    path = urlparse(url).path.rstrip('/').lower()
    return 'anthropic_messages' if path.endswith(('/anthropic', '/anthropic/v1')) else None


metadata = types.ModuleType('agent.model_metadata')
exec('from urllib.parse import urlparse\n' + METADATA, metadata.__dict__)
sys.modules['agent.model_metadata'] = metadata

exec(BEFORE)
upstream = _anthropic_base_url_override_ok
exec(AFTER)
fixed = _anthropic_base_url_override_ok

for address in ADDRESSES:
    assert not upstream(address), f'Hermes takes {address} by itself: drop the fix'
    assert fixed(address), f'Hermes would leave {address} for api.anthropic.com'

for address in ('https://api.anthropic.com', 'https://gateway.example/anthropic'):
    assert upstream(address) and fixed(address), address
for address in ('', 'https://openrouter.ai/api/v1', 'http://127.0.0.1:11434/v1',
                'http://example.com/_link/model', 'http://127.0.0.1/_link/model?route=other'):
    assert not upstream(address) and not fixed(address), address
