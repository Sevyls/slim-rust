<?php

require __DIR__ . '/php/config/env/env.prod.php';

$settings['db']['host'] = '127.0.0.1';
$settings['db']['port'] = (int) $_SERVER['BENCH_MYSQL_PORT'];
$settings['db']['database'] = $_SERVER['BENCH_DATABASE'];
$settings['db']['username'] = 'root';
$settings['db']['password'] = $_SERVER['BENCH_MYSQL_PASSWORD'];
$settings['db']['persistent'] = true;
$settings['db']['flags'][PDO::ATTR_PERSISTENT] = true;
$settings['smtp']['type'] = 'null';
