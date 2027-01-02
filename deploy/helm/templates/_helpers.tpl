{{- define "x.name" -}}{{ .Release.Name | trunc 40 | trimSuffix "-" }}-hub{{- end }}
{{- define "x.account" -}}{{ .Values.serviceAccount.name | default (include "x.name" .) }}{{- end }}
{{- define "x.settings" -}}{{ .Values.settings.existingSecret | default (printf "%s-settings" (include "x.name" .)) }}{{- end }}
{{- define "x.labels" -}}
app.kubernetes.io/name: crossdock
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end }}
{{- define "x.container" -}}
image: {{ .Values.image }}
env:
  - { name: ENV_FILE, value: /etc/crossdock/.env }
{{- range $name, $value := dict "K8S_RUN_CPU_REQUEST" .Values.runs.cpuRequest "K8S_RUN_MEMORY_REQUEST" .Values.runs.memoryRequest "K8S_RUN_STORAGE_REQUEST" .Values.runs.storageRequest "K8S_RUN_CPU_LIMIT" .Values.runs.cpuLimit "K8S_RUN_MEMORY_LIMIT" .Values.runs.memoryLimit "K8S_RUN_STORAGE_LIMIT" .Values.runs.storageLimit }}
{{- if $value }}
  - { name: {{ $name }}, value: {{ $value | quote }} }
{{- end }}
{{- end }}
volumeMounts:
  - { name: settings, mountPath: /etc/crossdock, readOnly: true }
  - { name: data, mountPath: /work }
securityContext: { allowPrivilegeEscalation: false, capabilities: { drop: [ALL] } }
resources: {{- toYaml .Values.hub.resources | nindent 2 }}
{{- end }}
{{- define "x.arguments" -}}
- serve
- --bind=0.0.0.0:9096
- --data-dir=/work/hub_data
- --k8s-namespace={{ .Release.Namespace }}
- --k8s-image={{ .Values.image }}
- --k8s-pull-secret={{ .Values.imagePullSecret }}
- --k8s-settings-secret={{ include "x.settings" . }}
{{- end }}
