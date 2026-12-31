# Installation Credentials

**Installation credentials prove which installation is asking.** Beside them,
each installation keeps a sealing secret, which opens what was sealed to
it. The module that provides a credential owns its enrollment, storage
and revocation, and a caller receives only the credential one operation
needs.

## Sealing Secret

The sealing secret authenticates no one: it only opens what
was sealed to this installation. The Secretive library owns it. A sender encrypts a transfer
for the receiver's public key and binds it to the named purpose and recipient.
The receiving process drops the secret when it ends. A restartable hosted
transfer must enforce its own expiry and deletion rules.

## Device Code

A device enrollment code lets an account provider associate a person's
approval with a waiting installation. Treat the code as a secret, limit its
lifetime, and refuse attempts after expiry or revocation.
