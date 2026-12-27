# Data Model and State Machines

## 1. Application

Suggested fields: - id - name - artifact_type - version - status -
java_home (optional, path-sensitive) - jvm_args (secret-aware policy) -
application_args - working_directory - context_path (WAR) -
backend_address (JAR) - health_check_config - active_deployment_id -
created_at - updated_at - revision

## 2. Deployment

-   id
-   application_id
-   artifact_name
-   artifact_type
-   artifact_checksum
-   version
-   storage_path
-   status
-   created_at
-   activated_at
-   created_by

## 3. Operation

-   id
-   type
-   target_type
-   target_id
-   status
-   progress
-   created_at
-   started_at
-   completed_at
-   result_summary
-   safe_error_code
-   safe_error_message

## 4. Application state machine

``` text
REGISTERED -> VALIDATING -> DEPLOYING -> STARTING -> RUNNING
                                      |             |
                                      v             v
                                    FAILED       UNHEALTHY
RUNNING -> STOPPING -> STOPPED
RUNNING -> RESTARTING -> STARTING
```

Document allowed transitions and reject invalid transitions. Recovery
from FAILED must be explicit.

## 5. Operation state machine

``` text
ACCEPTED -> RUNNING -> SUCCEEDED
                   -> FAILED
                   -> CANCELLED
```

Operation state must be persisted so the Console can recover after
reconnecting.

## 6. Database rules

-   Use migrations.
-   Add indexes for common lookup paths.
-   Use transactions for deployment metadata transitions.
-   Never store plaintext passwords or raw secret values.
-   Define retention/cleanup policies for old operations and audit
    events.
