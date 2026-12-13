#!/bin/bash
# Test 404 handling: an unknown model is an Anthropic-format not_found_error that lists the models

PROXY_URL="${PROXY_URL:-http://127.0.0.1:8080}"

echo "🔍 Testing 404 Model Not Found Response"
echo "========================================"
echo ""

echo "📤 Requesting non-existent model..."
echo ""

# Request a model that definitely doesn't exist
PAYLOAD='{"model":"definitely-not-a-real-model-12345","messages":[{"role":"user","content":"test"}],"max_tokens":50,"stream":true}'

body_file=$(mktemp)
status=$(curl -s -o "$body_file" -w '%{http_code}' "$PROXY_URL/v1/messages" \
  -H 'Content-Type: application/json' \
  -H 'Authorization: Bearer test' \
  -d "$PAYLOAD")
response=$(cat "$body_file")
rm -f "$body_file"

echo "📥 Response received (HTTP $status):"
echo ""

if [ "$status" = "404" ]; then
  echo "✅ HTTP status is 404"
else
  echo "❌ Expected HTTP 404, got $status"
  exit 1
fi

if echo "$response" | grep -q '"type":"error"'; then
  echo "✅ Anthropic error envelope"
else
  echo "❌ Missing Anthropic error envelope"
  exit 1
fi

if echo "$response" | grep -q '"not_found_error"'; then
  echo "✅ Error type is not_found_error"
else
  echo "❌ Error type is not not_found_error"
  exit 1
fi

# Check for model list content
if echo "$response" | grep -q "Available Models"; then
  echo "✅ Contains available models list"
else
  echo "❌ Missing available models list"
  exit 1
fi

# Check for helpful instructions
if echo "$response" | grep -q "/model"; then
  echo "✅ Contains model switching instructions"
else
  echo "❌ Missing model switching instructions"
  exit 1
fi

if echo "$response" | grep -q "message_start"; then
  echo "❌ Error was sent as a message stream"
  exit 1
fi

echo ""
echo "✅ All 404 handling checks passed!"
echo ""
