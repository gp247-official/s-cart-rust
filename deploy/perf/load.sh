#!/bin/sh
# Puts the files of `generate.mjs` into the database of a test site. Run it in the folder of the site's `compose.yaml`:
#
#   sh load.sh <folder with the .csv files>
#
# It only adds rows, and only to a site named for this purpose: SCART_INSTANCE in `.env` has to begin with `perf`. There is
# no command to take the rows out again; remove the whole test site instead (`docker compose down -v` in its folder).
set -eu

files=${1:?"usage: sh load.sh <folder with the .csv files>"}

instance=$(sed -n 's/^SCART_INSTANCE=//p' .env | tail -n 1 | tr -d "\"'\r")
case $instance in
    perf*) ;;
    *)
        echo "Refused: SCART_INSTANCE in .env is '$instance'. Made-up data only goes into a site whose name begins with 'perf'." >&2
        exit 1
        ;;
esac

run_sql() {
    docker compose exec -T postgres psql --username=scart --dbname=scart --quiet --set=ON_ERROR_STOP=1 "$@"
}

for table in category category_description product product_description product_category customer order order_detail order_total; do
    file="$files/gp247_shop_$table.csv"
    columns=$(head -n 1 "$file" | tr -d '\r')
    echo "$table"
    run_sql --command="\\copy gp247_shop_$table ($columns) FROM STDIN WITH (FORMAT csv, HEADER true)" <"$file"
done
# The tables of the server itself are not this account's to clean, and it says so for each of them.
run_sql --command='SET client_min_messages = error' --command='VACUUM ANALYZE'
