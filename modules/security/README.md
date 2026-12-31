# Security

Local Link keeps your secrets and runs every program in a sandbox. The
secret module owns the secrets, and the sandbox module owns the sandbox.

<!-- docs-tree:start -->

## Docs

### Pages

- [Credentials](docs/config/credentials/README.md): A credential is a secret that proves who is asking
  - [Held Credentials](docs/config/credentials/held.md): Held credentials are the credentials you hold for other services, such as a model provider's API key
  - [Agent Credentials](docs/config/credentials/agent.md): Agent credentials prove a call comes from an agent, and keep another program from acting as the agent
  - [Installation Credentials](docs/config/credentials/installation.md): Installation credentials prove which installation is asking
  - [Access Tokens](docs/config/credentials/access-token.md): An access token proves who is calling, which service the caller may reach, and until when
  - [Webhook Secrets](docs/config/credentials/webhook.md): A webhook secret proves a post from outside comes from the sender that holds the secret

### Modules

- [Sandbox Module](sandbox/README.md): The sandbox module, `lnk-sandbox`: the one sandbox Link runs every harness in, and anything else
- [Secret Module](secret/README.md): The secret module, `lnk-secret`, keeps your secrets on this machine and gives them only where you grant them

<!-- docs-tree:end -->
