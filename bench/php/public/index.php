<?php
// Benchmark demo: the same app as bench/rust/src/main.rs.

use Psr\Http\Message\ResponseInterface as Response;
use Psr\Http\Message\ServerRequestInterface as Request;
use Psr\Http\Server\RequestHandlerInterface as Handler;
use Slim\Exception\HttpNotFoundException;
use Slim\Factory\AppFactory;

require __DIR__ . '/../vendor/autoload.php';

$users = [
    1 => ['id' => 1, 'username' => 'bill.gates', 'firstName' => 'Bill', 'lastName' => 'Gates'],
    2 => ['id' => 2, 'username' => 'steve.jobs', 'firstName' => 'Steve', 'lastName' => 'Jobs'],
    3 => ['id' => 3, 'username' => 'mark.zuckerberg', 'firstName' => 'Mark', 'lastName' => 'Zuckerberg'],
];

$app = AppFactory::create();

$app->get('/', function (Request $request, Response $response) {
    $response->getBody()->write('Hello world!');
    return $response;
});
$app->get('/hello/{name}', function (Request $request, Response $response, array $args) {
    $response->getBody()->write("Hello, {$args['name']}");
    return $response;
});
$app->get('/users/{id}', function (Request $request, Response $response, array $args) use ($users) {
    $user = $users[(int) $args['id']] ?? throw new HttpNotFoundException($request);
    $response->getBody()->write(json_encode($user));
    return $response->withHeader('Content-Type', 'application/json');
});
$app->post('/echo', function (Request $request, Response $response) {
    $response->getBody()->write(json_encode($request->getParsedBody()));
    return $response->withHeader('Content-Type', 'application/json');
});

$app->add(function (Request $request, Handler $handler): Response {
    return $handler->handle($request)->withHeader('X-Powered-By', 'Slim');
});
$app->addRoutingMiddleware();
$app->addBodyParsingMiddleware();
$app->addErrorMiddleware(false, false, false);

$app->run();
